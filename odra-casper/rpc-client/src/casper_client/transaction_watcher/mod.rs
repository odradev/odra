//! Transaction watcher for monitoring Casper network events.

mod event_matcher;

pub use event_matcher::ProcessedTransaction;

use crate::casper_client::configuration::CasperClientConfiguration;
use crate::casper_client::rpc::{events_http_client, rpc_http_client, rpc_url, GET_TRANSACTION};
use crate::error::LivenetError;
use crate::log;
use casper_types::contract_messages::Messages;
use casper_types::execution::ExecutionResult;
use casper_types::{Key, TransactionHash};
use futures_util::StreamExt;
use reqwest_eventsource::{Event, EventSource};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::Instant;

/// How long [TransactionWatcher::start_watching] waits for the event stream to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How often the node is asked (`info_get_transaction`) whether the transaction was executed,
/// next to the event stream.
const POLL_INTERVAL: Duration = Duration::from_secs(10);
/// A stream that delivers nothing for this long is reopened, from the last event it delivered.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// After the node reports the transaction executed, how long the stream still has to deliver
/// its event, which carries the messages (native events) the node's answer does not.
const MESSAGES_GRACE: Duration = Duration::from_secs(5);
/// Reopening attempts of a stream that delivers nothing; after them only the node is asked.
const MAX_REOPENS: u32 = 5;
/// Every this many events, the count and the last event id are logged (debug).
const LOG_EVERY: u64 = 1000;

/// How a watch waits: the stream, and the node next to it.
#[derive(Clone, Copy, Debug)]
struct Timing {
    poll_interval: Duration,
    idle_timeout: Duration,
    messages_grace: Duration,
    /// The wait before the first reopening of a stream; it doubles for each next one.
    reopen_delay: Duration
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll_interval: POLL_INTERVAL,
            idle_timeout: IDLE_TIMEOUT,
            messages_grace: MESSAGES_GRACE,
            reopen_delay: Duration::from_secs(1)
        }
    }
}

/// Monitors the Casper network event stream for transaction processing events.
pub struct TransactionWatcher {
    events_url: String,
    node_address: String,
    timeout: Duration,
    connect_timeout: Duration,
    timing: Timing,
    /// The HTTP client of the stream, with the CSPR.cloud token if one is set.
    client: reqwest::Client,
    /// The HTTP client of the `info_get_transaction` requests, with the token too.
    rpc: reqwest::Client
}

impl TransactionWatcher {
    /// # Panics
    ///
    /// When `cfg.cspr_cloud_auth_token` is not a valid HTTP header value, see
    /// [CasperClient::new](crate::casper_client::CasperClient::new).
    pub fn new(cfg: &CasperClientConfiguration, timeout: Duration) -> Self {
        Self {
            events_url: cfg.events_url.clone(),
            node_address: cfg.node_address().to_string(),
            timeout,
            connect_timeout: CONNECT_TIMEOUT,
            timing: Timing::default(),
            client: events_http_client(cfg.cspr_cloud_auth_token.as_deref()),
            rpc: rpc_http_client(cfg.cspr_cloud_auth_token.as_deref())
        }
    }

    /// Starts watching the event stream and returns an active watch handle.
    /// Waits for the connection to open so a transaction submitted right after
    /// this returns can't have its event missed.
    ///
    /// Fails with [LivenetError::ClientError] when the stream cannot be opened (the connection
    /// is refused, the server answers with an error) or does not open within 30 seconds: then
    /// the transaction must not be sent, its result could not be seen.
    pub async fn start_watching(&self) -> Result<TransactionWatch, LivenetError> {
        log::debug(format!(
            "[WATCHER] Connecting to events stream: {}",
            self.events_url
        ));
        // `EventSource::new` only builds the request; it is sent at the first poll. The first
        // item of a stream is `Event::Open`, yielded once the server has answered.
        let mut es = EventSource::new(self.client.get(&self.events_url)).map_err(|e| {
            LivenetError::ClientError(format!("Error connecting to event stream: {}", e))
        })?;
        let error = match tokio::time::timeout(self.connect_timeout, es.next()).await {
            Ok(Some(Ok(_))) => {
                log::debug("[WATCHER] Events stream open.");
                return Ok(TransactionWatch {
                    es,
                    timeout: self.timeout,
                    timing: self.timing,
                    events_url: self.events_url.clone(),
                    client: self.client.clone(),
                    rpc_url: rpc_url(&self.node_address),
                    rpc: self.rpc.clone()
                });
            }
            Ok(Some(Err(e))) => format!("Error connecting to event stream: {}", e),
            Ok(None) => String::from("Event stream closed before it opened."),
            Err(_) => String::from("Timeout connecting to event stream.")
        };
        es.close();
        Err(LivenetError::ClientError(error))
    }
}

/// An active watch handle connected to the Casper event stream.
pub struct TransactionWatch {
    es: EventSource,
    timeout: Duration,
    timing: Timing,
    events_url: String,
    client: reqwest::Client,
    rpc_url: String,
    rpc: reqwest::Client
}

/// The event stream of a watch, reopened when it ends, fails or goes silent.
struct Stream {
    es: Option<EventSource>,
    /// The URL to reopen the stream with, and when: set while it waits to be reopened.
    reopen_at: Option<(String, Instant)>,
    events_url: String,
    client: reqwest::Client,
    /// The id of the last event read, to reopen the stream from it.
    last_id: Option<String>,
    /// When the stream last delivered something (or was opened).
    last_activity: Instant,
    /// Reopenings since the stream last delivered an event.
    reopens: u32,
    reopen_delay: Duration,
    count: u64
}

impl Stream {
    /// The next event, or `None` once the stream was given up (then it never yields again).
    /// Cancel safe: dropping the future loses no event.
    async fn next_message(&mut self, idle_timeout: Duration) -> Option<String> {
        loop {
            if self.es.is_none() {
                let Some((url, at)) = self.reopen_at.clone() else {
                    return std::future::pending().await;
                };
                tokio::time::sleep_until(at).await;
                self.reopen_at = None;
                self.last_activity = Instant::now();
                self.es = EventSource::new(self.client.get(&url)).ok();
                continue;
            }
            let es = self.es.as_mut().expect("checked");
            let deadline = self.last_activity + idle_timeout;
            let why = match tokio::time::timeout_at(deadline, es.next()).await {
                Ok(Some(Ok(Event::Open))) => {
                    self.last_activity = Instant::now();
                    continue;
                }
                Ok(Some(Ok(Event::Message(msg)))) => {
                    self.last_activity = Instant::now();
                    self.reopens = 0;
                    self.count += 1;
                    if !msg.id.is_empty() {
                        self.last_id = Some(msg.id);
                    }
                    if self.count.is_multiple_of(LOG_EVERY) {
                        log::debug(format!(
                            "[WATCHER] {} events read, last id {}",
                            self.count,
                            self.last_id.as_deref().unwrap_or("-")
                        ));
                    }
                    return Some(msg.data);
                }
                Ok(Some(Err(e))) => format!("failed: {e}"),
                Ok(None) => String::from("ended"),
                Err(_) => format!("delivered nothing for {}s", idle_timeout.as_secs())
            };
            self.reopen(&why);
        }
    }

    fn reopen(&mut self, why: &str) {
        if let Some(mut es) = self.es.take() {
            es.close();
        }
        if self.reopens >= MAX_REOPENS {
            log::debug(format!(
                "[WATCHER] The events stream {why} again; reading the result from the node only."
            ));
            return;
        }
        // 1, 2, 4, 8 and 16 seconds.
        let delay = self.reopen_delay * (1 << self.reopens);
        self.reopens += 1;
        let url = reopen_url(&self.events_url, self.last_id.as_deref());
        log::debug(format!(
            "[WATCHER] The events stream {why} after {} events; reopening it in {}s: {url}",
            self.count,
            delay.as_secs()
        ));
        self.reopen_at = Some((url, Instant::now() + delay));
    }
}

/// The events URL to reopen a stream with: from the event after `last_id` when there is one
/// (`start_from`, which the node's event server keeps a window of events for).
fn reopen_url(events_url: &str, last_id: Option<&str>) -> String {
    let (Some(last_id), Ok(mut url)) = (last_id, reqwest::Url::parse(events_url)) else {
        return events_url.to_string();
    };
    let next = last_id
        .parse::<u64>()
        .map(|id| (id + 1).to_string())
        .unwrap_or_else(|_| last_id.to_string());
    let others: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(name, _)| name != "start_from")
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(others)
        .append_pair("start_from", &next);
    url.to_string()
}

impl TransactionWatch {
    /// Waits up to `timeout` instead of the watcher's default, e.g. for a transaction whose
    /// other signatures are still being collected.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Waits for a transaction to be processed: its event in the stream, or the node's answer
    /// to `info_get_transaction`, asked every 10 seconds. A stream that ends, fails or delivers
    /// nothing for a minute is reopened from its last event, and given up after a few tries.
    ///
    /// The node's answer has no messages: when it comes first, the stream gets a few more
    /// seconds to deliver the event with them; without it, the transaction's native events are
    /// not read (a warning says so when it emitted any).
    pub async fn wait_for_transaction_hash(
        self,
        transaction_hash: &TransactionHash
    ) -> Result<ProcessedTransaction, LivenetError> {
        log::debug(format!(
            "[WATCHER] Starting to monitor for transaction: {}",
            transaction_hash
        ));
        let hash = transaction_hash.to_hex_string();
        let timing = self.timing;
        let deadline = Instant::now() + self.timeout;
        let mut stream = Stream {
            es: Some(self.es),
            reopen_at: None,
            events_url: self.events_url,
            client: self.client,
            last_id: None,
            last_activity: Instant::now(),
            reopens: 0,
            reopen_delay: timing.reopen_delay,
            count: 0
        };
        let mut next_poll = Instant::now() + timing.poll_interval;
        // The node's answer, waiting for the stream's event with the messages.
        let mut executed: Option<(ExecutionResult, Instant)> = None;
        log::debug("[WATCHER] Monitoring stream for events...");

        loop {
            let wake = match &executed {
                Some((_, until)) => *until,
                None => next_poll
            }
            .min(deadline);
            tokio::select! {
                data = stream.next_message(timing.idle_timeout) => {
                    let Some(data) = data else { continue };
                    if let Some(result) = event_matcher::find_result(&data, &hash)? {
                        log::debug(format!(
                            "[WATCHER] FOUND transaction in event #{}!",
                            stream.count
                        ));
                        stream.close();
                        return Ok(result);
                    }
                }
                _ = tokio::time::sleep_until(wake) => {
                    let now = Instant::now();
                    if let Some((_, until)) = &executed {
                        if now >= *until {
                            let (execution_result, _) = executed.take().expect("checked");
                            stream.close();
                            return Ok(without_messages(&hash, execution_result));
                        }
                    }
                    if now >= deadline {
                        stream.close();
                        return Err(LivenetError::ExecutionError(String::from(
                            "Timeout waiting for transaction to be processed."
                        )));
                    }
                    if executed.is_none() && now >= next_poll {
                        next_poll = now + timing.poll_interval;
                        if let Some(result) =
                            executed_on_node(&self.rpc, &self.rpc_url, transaction_hash).await
                        {
                            log::debug(format!(
                                "[WATCHER] The node reports transaction {hash} executed; \
                                 waiting {}s for its event.",
                                timing.messages_grace.as_secs()
                            ));
                            if stream.given_up() {
                                return Ok(without_messages(&hash, result));
                            }
                            executed = Some((result, now + timing.messages_grace));
                        }
                    }
                }
            }
        }
    }
}

impl Stream {
    fn close(&mut self) {
        self.reopen_at = None;
        if let Some(mut es) = self.es.take() {
            es.close();
        }
    }

    /// Whether the stream was given up: nothing open and nothing to reopen.
    fn given_up(&self) -> bool {
        self.es.is_none() && self.reopen_at.is_none()
    }
}

/// The result read from the node, whose answer has no messages.
fn without_messages(hash: &str, execution_result: ExecutionResult) -> ProcessedTransaction {
    let emitted = emitted_messages(&execution_result);
    if emitted > 0 {
        log::warn(format!(
            "Transaction {hash} was executed, but the events stream did not deliver it: its result \
             was read from the node, without the {emitted} native event(s) it emitted."
        ));
    } else {
        log::debug(format!(
            "[WATCHER] Transaction {hash}: result read from the node (no native events)."
        ));
    }
    ProcessedTransaction {
        execution_result,
        messages: Messages::new()
    }
}

/// How many messages (native events) an execution wrote: one `Key::Message` with an index each.
fn emitted_messages(execution_result: &ExecutionResult) -> usize {
    match execution_result {
        ExecutionResult::V2(result) => result
            .effects
            .transforms()
            .iter()
            .filter(|transform| {
                matches!(transform.key(), Key::Message(addr) if addr.message_index().is_some())
            })
            .count(),
        ExecutionResult::V1(_) => 0
    }
}

/// The execution result of the transaction when the node has executed it. Every failure (the
/// node does not know the transaction yet, the request fails) means "not yet": the stream and
/// the next poll go on.
async fn executed_on_node(
    rpc: &reqwest::Client,
    rpc_url: &str,
    transaction_hash: &TransactionHash
) -> Option<ExecutionResult> {
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": GET_TRANSACTION,
        "params": { "transaction_hash": transaction_hash, "finalized_approvals": true }
    });
    let answer: Value = match rpc.post(rpc_url).json(&request).send().await {
        Ok(response) => match response.json().await {
            Ok(answer) => answer,
            Err(e) => {
                log::debug(format!(
                    "[WATCHER] {GET_TRANSACTION}: unreadable answer: {e}"
                ));
                return None;
            }
        },
        Err(e) => {
            log::debug(format!("[WATCHER] {GET_TRANSACTION} failed: {e}"));
            return None;
        }
    };
    let result = answer
        .get("result")?
        .get("execution_info")?
        .get("execution_result")?;
    if result.is_null() {
        return None;
    }
    match serde_json::from_value(result.clone()) {
        Ok(result) => Some(result),
        Err(e) => {
            log::debug(format!(
                "[WATCHER] {GET_TRANSACTION}: unreadable execution result: {e}"
            ));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    //! The events URL is a local port: closed (the connection is refused) or bound by a socket
    //! that accepts the connection and never answers. Nothing reaches a node.
    use super::TransactionWatcher;
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::error::LivenetError;
    use std::time::Duration;

    fn start_watching(events_url: &str, connect_timeout: Duration) -> LivenetError {
        let configuration = CasperClientConfiguration {
            node_address: "http://127.0.0.1:1".to_string(),
            events_url: events_url.to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: None,
            account: None,
            signing_transport: Default::default()
        };
        let mut watcher = TransactionWatcher::new(&configuration, Duration::from_secs(60));
        watcher.connect_timeout = connect_timeout;
        match crate::utils::block_on(watcher.start_watching()) {
            Ok(_) => panic!("the stream should not open"),
            Err(e) => e
        }
    }

    #[test]
    fn a_stream_that_cannot_be_opened_is_a_client_error() {
        match start_watching("http://127.0.0.1:1/events", Duration::from_secs(30)) {
            LivenetError::ClientError(message) => assert!(
                message.starts_with("Error connecting to event stream"),
                "{message}"
            ),
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn a_stream_that_does_not_open_in_time_is_a_client_error() {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/events", silent.local_addr().unwrap());
        let started = std::time::Instant::now();
        match start_watching(&url, Duration::from_millis(300)) {
            LivenetError::ClientError(message) => {
                assert_eq!(message, "Timeout connecting to event stream.")
            }
            other => panic!("unexpected {other:?}")
        }
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(300), "{waited:?}");
        assert!(waited < Duration::from_secs(30), "{waited:?}");
    }

    /// The waiting part: a mock node on a local port serving the event stream (`GET`) and
    /// `info_get_transaction` (`POST`), with test timings in milliseconds.
    mod waiting {
        use super::super::{reopen_url, Timing, TransactionWatcher};
        use crate::casper_client::configuration::CasperClientConfiguration;
        use crate::error::LivenetError;
        use casper_types::execution::{Effects, ExecutionResult, ExecutionResultV2};
        use casper_types::{account::AccountHash, Gas, InitiatorAddr, TransactionHash, U512};
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::{TcpListener, TcpStream};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        const HASH: [u8; 32] = [1; 32];

        fn execution_result(consumed: u64) -> ExecutionResult {
            ExecutionResult::V2(Box::new(ExecutionResultV2 {
                initiator: InitiatorAddr::AccountHash(AccountHash::new([7; 32])),
                error_message: None,
                current_price: 1,
                limit: Gas::new(10_000),
                consumed: Gas::new(consumed),
                cost: U512::zero(),
                refund: U512::zero(),
                transfers: vec![],
                size_estimate: 0,
                effects: Effects::new()
            }))
        }

        /// The `TransactionProcessed` event of [HASH], as an SSE frame with `id`.
        fn processed_event(id: u64, consumed: u64) -> String {
            let event = serde_json::json!({
                "TransactionProcessed": {
                    "transaction_hash": { "Version1": TransactionHash::from_raw(HASH).to_hex_string() },
                    "execution_result": execution_result(consumed)
                }
            });
            format!("id: {id}\ndata: {event}\n\n")
        }

        fn other_event(id: u64) -> String {
            format!("id: {id}\ndata: {{\"BlockAdded\":{{}}}}\n\n")
        }

        /// What the mock node does.
        #[derive(Clone, Default)]
        struct Script {
            /// For each stream request in turn: the frames it sends; then it stays open and
            /// silent. Requests past the list end at once.
            streams: Vec<Vec<String>>,
            /// When set, `info_get_transaction` reports the transaction executed with it
            /// (else the node does not know it).
            executed: Option<ExecutionResult>
        }

        struct MockNode {
            url: String,
            requests: Arc<Mutex<Vec<String>>>
        }

        impl MockNode {
            fn start(script: Script) -> Self {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let url = format!("http://{}", listener.local_addr().unwrap());
                let requests = Arc::new(Mutex::new(Vec::new()));
                let log = requests.clone();
                let streams_served = Arc::new(Mutex::new(0usize));
                std::thread::spawn(move || {
                    for connection in listener.incoming().flatten() {
                        let (log, script, served) =
                            (log.clone(), script.clone(), streams_served.clone());
                        std::thread::spawn(move || Self::serve(connection, &log, &script, &served));
                    }
                });
                Self { url, requests }
            }

            fn requests(&self) -> Vec<String> {
                self.requests.lock().unwrap().clone()
            }

            fn serve(
                mut connection: TcpStream,
                log: &Mutex<Vec<String>>,
                script: &Script,
                served: &Mutex<usize>
            ) {
                let mut reader = BufReader::new(connection.try_clone().unwrap());
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() {
                    return;
                }
                let mut content_length = 0;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            content_length = value.trim().parse().unwrap();
                        }
                    }
                }
                let request: Vec<&str> = request_line.split_whitespace().take(2).collect();
                log.lock().unwrap().push(request.join(" "));

                if request[0] == "GET" {
                    let index = {
                        let mut served = served.lock().unwrap();
                        *served += 1;
                        *served - 1
                    };
                    let _ = connection
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
                    let Some(frames) = script.streams.get(index) else {
                        return;
                    };
                    for frame in frames {
                        let _ = connection.write_all(frame.as_bytes());
                    }
                    // Open and silent for longer than any test.
                    std::thread::sleep(Duration::from_secs(60));
                    return;
                }

                let mut body = vec![0; content_length];
                reader.read_exact(&mut body).unwrap();
                let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["method"], "info_get_transaction");
                let response = match &script.executed {
                    Some(result) => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": body["id"],
                        "result": {
                            "api_version": "2.0.0",
                            "execution_info": {
                                "block_hash": "00".repeat(32),
                                "block_height": 10,
                                "execution_result": result
                            }
                        }
                    }),
                    None => serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": body["id"],
                        "error": { "code": -32000, "message": "No such transaction" }
                    })
                }
                .to_string();
                let _ = write!(
                    connection,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{}",
                    response.len(),
                    response
                );
            }
        }

        fn watcher(node: &MockNode, timeout: Duration) -> TransactionWatcher {
            let configuration = CasperClientConfiguration {
                node_address: node.url.clone(),
                events_url: format!("{}/events", node.url),
                chain_name: "casper-net-1".to_string(),
                secret_keys: vec![],
                secret_key_paths: vec![],
                cspr_cloud_auth_token: None,
                gas_price_tolerance: 1,
                ttl: 300,
                state_root_hash: None,
                account: None,
                signing_transport: Default::default()
            };
            let mut watcher = TransactionWatcher::new(&configuration, timeout);
            watcher.timing = Timing {
                poll_interval: Duration::from_millis(200),
                idle_timeout: Duration::from_millis(300),
                messages_grace: Duration::from_millis(200),
                reopen_delay: Duration::from_millis(50)
            };
            watcher
        }

        fn wait(watcher: &TransactionWatcher) -> Result<(ExecutionResult, Duration), LivenetError> {
            let started = Instant::now();
            crate::utils::block_on(async {
                let watch = watcher.start_watching().await?;
                watch
                    .wait_for_transaction_hash(&TransactionHash::from_raw(HASH))
                    .await
            })
            .map(|processed| (processed.execution_result, started.elapsed()))
        }

        fn consumed(result: &ExecutionResult) -> u64 {
            match result {
                ExecutionResult::V2(result) => result.consumed.value().as_u64(),
                ExecutionResult::V1(_) => unreachable!()
            }
        }

        #[test]
        fn a_silent_stream_does_not_hide_a_transaction_the_node_executed() {
            // The stream opens and never delivers anything, like the one kpob's deploy waited
            // on for its whole TTL.
            let node = MockNode::start(Script {
                streams: vec![vec![]],
                executed: Some(execution_result(42))
            });
            let (result, waited) = wait(&watcher(&node, Duration::from_secs(30))).unwrap();
            assert_eq!(consumed(&result), 42);
            // One poll interval and the grace for the event, not the timeout.
            assert!(waited < Duration::from_secs(3), "{waited:?}");
            assert!(node.requests().contains(&"POST /rpc".to_string()));
        }

        #[test]
        fn the_event_still_wins_when_the_stream_delivers_it() {
            let node = MockNode::start(Script {
                streams: vec![vec![other_event(1), processed_event(2, 7)]],
                executed: None
            });
            let (result, _) = wait(&watcher(&node, Duration::from_secs(30))).unwrap();
            assert_eq!(consumed(&result), 7);
        }

        #[test]
        fn a_stream_that_goes_silent_is_reopened_from_its_last_event() {
            // The first stream delivers event 41 and goes silent; the reopened one, asked to
            // start from 42, delivers the transaction. The node never knows it.
            let node = MockNode::start(Script {
                streams: vec![vec![other_event(41)], vec![processed_event(42, 9)]],
                executed: None
            });
            let (result, _) = wait(&watcher(&node, Duration::from_secs(30))).unwrap();
            assert_eq!(consumed(&result), 9);
            let gets: Vec<String> = node
                .requests()
                .into_iter()
                .filter(|r| r.starts_with("GET"))
                .collect();
            assert_eq!(
                gets,
                ["GET /events", "GET /events?start_from=42"],
                "{gets:?}"
            );
        }

        #[test]
        fn without_the_event_and_the_execution_the_wait_ends_at_its_timeout() {
            // Every stream ends at once; after the reopenings only the node is asked.
            let node = MockNode::start(Script::default());
            let watcher = watcher(&node, Duration::from_secs(3));
            match wait(&watcher) {
                Err(LivenetError::ExecutionError(message)) => {
                    assert_eq!(message, "Timeout waiting for transaction to be processed.")
                }
                other => panic!("unexpected {other:?}")
            }
            let gets = node
                .requests()
                .iter()
                .filter(|r| r.starts_with("GET"))
                .count();
            // The first stream and five reopenings.
            assert_eq!(gets, 6, "{:?}", node.requests());
        }

        #[test]
        fn a_reopened_stream_starts_after_the_last_event() {
            assert_eq!(
                reopen_url("http://node:9999/events", Some("41")),
                "http://node:9999/events?start_from=42"
            );
            assert_eq!(
                reopen_url("http://node:9999/events?start_from=3&x=1", Some("41")),
                "http://node:9999/events?x=1&start_from=42"
            );
            assert_eq!(
                reopen_url("http://node:9999/events", None),
                "http://node:9999/events"
            );
        }
    }
}
