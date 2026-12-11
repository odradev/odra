//! Transaction watcher for monitoring Casper network events.

mod event_matcher;

pub use event_matcher::ProcessedTransaction;

use crate::casper_client::configuration::CasperClientConfiguration;
use crate::casper_client::rpc::{events_http_client, rpc_http_client, rpc_url, GET_BLOCK};
use crate::error::LivenetError;
use crate::log;
use casper_types::TransactionHash;
use futures_util::StreamExt;
use reqwest_eventsource::{Error as EventSourceError, Event, EventSource};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// How long [TransactionWatcher::start_watching] waits for the event stream to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a block from the stream may stay unknown to the node before the stream is taken for
/// another network's (the node may be a few blocks behind the stream).
const NETWORK_CHECK_GRACE: Duration = Duration::from_secs(120);

/// Monitors the Casper network event stream for transaction processing events.
pub struct TransactionWatcher {
    events_url: String,
    timeout: Duration,
    connect_timeout: Duration,
    /// The HTTP client of the stream, with the CSPR.cloud token if one is set.
    client: reqwest::Client,
    /// The node the blocks of the stream are checked against, see [NetworkCheck].
    network_check: NetworkCheck
}

impl TransactionWatcher {
    /// # Panics
    ///
    /// When `cfg.cspr_cloud_auth_token` is not a valid HTTP header value, see
    /// [CasperClient::new](crate::casper_client::CasperClient::new).
    pub fn new(cfg: &CasperClientConfiguration, timeout: Duration) -> Self {
        Self {
            events_url: cfg.events_url.clone(),
            timeout,
            connect_timeout: CONNECT_TIMEOUT,
            client: events_http_client(cfg.cspr_cloud_auth_token.as_deref()),
            network_check: NetworkCheck {
                events_url: cfg.events_url.clone(),
                node_address: cfg.node_address().to_string(),
                rpc_url: rpc_url(cfg.node_address()),
                rpc: rpc_http_client(cfg.cspr_cloud_auth_token.as_deref()),
                grace: NETWORK_CHECK_GRACE
            }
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
                    network_check: self.network_check.clone()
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
    network_check: NetworkCheck
}

impl TransactionWatch {
    /// Waits up to `timeout` instead of the watcher's default, e.g. for a transaction whose
    /// other signatures are still being collected.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Waits for a transaction to be processed in the connected event stream.
    pub async fn wait_for_transaction_hash(
        self,
        transaction_hash: &TransactionHash
    ) -> Result<ProcessedTransaction, LivenetError> {
        log::debug(format!(
            "[WATCHER] Starting to monitor for transaction: {}",
            transaction_hash
        ));
        let transaction_hash_str = transaction_hash.to_hex_string();

        tokio::time::timeout(
            self.timeout,
            Self::monitor_events_until_found(self.es, &transaction_hash_str, &self.network_check)
        )
        .await
        .map_err(|_| {
            LivenetError::ExecutionError(String::from(
                "Timeout waiting for transaction to be processed."
            ))
        })?
    }

    async fn monitor_events_until_found(
        mut es: EventSource,
        transaction_hash: &str,
        network_check: &NetworkCheck
    ) -> Result<ProcessedTransaction, LivenetError> {
        log::debug("[WATCHER] Monitoring stream for events...");

        let mut event_count = 0;
        // Until a block of the stream is found on the node; `Some(since)` once one was not.
        let mut same_network = false;
        let mut unknown_since: Option<Instant> = None;
        while let Some(event) = es.next().await {
            match event {
                // (Re)connection notice — nothing to match.
                Ok(Event::Open) => {}
                Ok(Event::Message(msg)) => {
                    event_count += 1;
                    if !same_network {
                        if let Some(block) = added_block(&msg.data) {
                            match network_check.check(&block, transaction_hash).await {
                                Err(e) => {
                                    es.close();
                                    return Err(e);
                                }
                                Ok(true) => {
                                    log::debug(format!(
                                        "[WATCHER] Block {} of the stream is on the node.",
                                        block.height
                                    ));
                                    same_network = true;
                                }
                                Ok(false) => {
                                    let since = *unknown_since.get_or_insert_with(Instant::now);
                                    if since.elapsed() >= network_check.grace {
                                        es.close();
                                        return Err(
                                            network_check.not_found(&block, transaction_hash)
                                        );
                                    }
                                }
                            }
                        }
                    }
                    if let Some(result) = event_matcher::find_result(&msg.data, transaction_hash)? {
                        log::debug(format!(
                            "[WATCHER] FOUND transaction in event #{}!",
                            event_count
                        ));
                        es.close();
                        return Ok(result);
                    }
                }
                // The stream closed without reconnecting — mirror the old
                // "stream ended, transaction not found" behaviour.
                Err(EventSourceError::StreamEnded) => break,
                Err(e) => {
                    return Err(LivenetError::ClientError(format!(
                        "Error reading event stream: {}",
                        e
                    )));
                }
            }
        }

        log::debug(format!(
            "[WATCHER] Stream ended after {} events, transaction not found",
            event_count
        ));

        Err(LivenetError::ClientError(
            "Stream ended, transaction not found.".to_string()
        ))
    }
}

/// A block announced by the stream (`BlockAdded`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct AddedBlock {
    height: u64,
    hash: String
}

/// The block of a `BlockAdded` event, `None` for any other event.
fn added_block(event_json: &str) -> Option<AddedBlock> {
    let event: Value = serde_json::from_str(event_json.trim()).ok()?;
    let added = event.get("BlockAdded")?;
    let block = added.get("block")?;
    let block = block.get("Version2").or_else(|| block.get("Version1"))?;
    Some(AddedBlock {
        height: block.get("header")?.get("height")?.as_u64()?,
        hash: added
            .get("block_hash")
            .or_else(|| block.get("hash"))?
            .as_str()?
            .to_lowercase()
    })
}

/// Checks that the stream comes from the node's network: the node has the stream's blocks.
/// A stream of another network (mainnet next to a testnet node, say) would never deliver the
/// transaction, and the wait would last until its timeout, up to the TTL of a transaction that
/// waits for signatures.
#[derive(Clone)]
struct NetworkCheck {
    events_url: String,
    node_address: String,
    rpc_url: String,
    rpc: reqwest::Client,
    grace: Duration
}

impl NetworkCheck {
    /// `Ok(true)` when the node has `block` at its height, `Ok(false)` when it has no block
    /// there yet (or cannot be asked), an error when it has another block there.
    async fn check(
        &self,
        block: &AddedBlock,
        transaction_hash: &str
    ) -> Result<bool, LivenetError> {
        match self.hash_at(block.height).await {
            Some(hash) if hash == block.hash => Ok(true),
            Some(hash) => Err(self.mismatch(block, &hash, transaction_hash)),
            None => Ok(false)
        }
    }

    /// The hash of the node's block at `height`, if it has one.
    async fn hash_at(&self, height: u64) -> Option<String> {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": GET_BLOCK,
            "params": { "block_identifier": { "Height": height } }
        });
        let answer: Value = match self.rpc.post(&self.rpc_url).json(&request).send().await {
            Ok(response) => response.json().await.ok()?,
            Err(e) => {
                log::debug(format!("[WATCHER] {GET_BLOCK} {height}: {e}"));
                return None;
            }
        };
        let block = answer
            .get("result")?
            .get("block_with_signatures")?
            .get("block")?;
        let block = block.get("Version2").or_else(|| block.get("Version1"))?;
        Some(block.get("hash")?.as_str()?.to_lowercase())
    }

    fn mismatch(
        &self,
        block: &AddedBlock,
        node_hash: &str,
        transaction_hash: &str
    ) -> LivenetError {
        LivenetError::ClientError(format!(
            "The events stream {} is not from the network of the node {}: its block {} is {}, the \
             node's is {node_hash}. Set ODRA_CASPER_LIVENET_EVENTS_URL to the stream of the node's \
             network. Transaction {transaction_hash} was sent and may still execute; check it on \
             the node.",
            self.events_url, self.node_address, block.height, block.hash
        ))
    }

    fn not_found(&self, block: &AddedBlock, transaction_hash: &str) -> LivenetError {
        LivenetError::ClientError(format!(
            "The events stream {} is not from the network of the node {}, or the node is far \
             behind it: the node has no block {} ({}) after {}s. Set \
             ODRA_CASPER_LIVENET_EVENTS_URL to the stream of the node's network. Transaction \
             {transaction_hash} was sent and may still execute; check it on the node.",
            self.events_url,
            self.node_address,
            block.height,
            block.hash,
            self.grace.as_secs()
        ))
    }
}

#[cfg(test)]
mod tests {
    //! The events URL is a local port: closed (the connection is refused) or bound by a socket
    //! that accepts the connection and never answers. Nothing reaches a node.
    use super::{added_block, AddedBlock, TransactionWatcher};
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::error::LivenetError;
    use casper_types::{Digest, TransactionHash, TransactionV1Hash};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    fn configuration(node_address: &str, events_url: &str) -> CasperClientConfiguration {
        CasperClientConfiguration {
            node_address: node_address.to_string(),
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
        }
    }

    fn start_watching(events_url: &str, connect_timeout: Duration) -> LivenetError {
        let configuration = configuration("http://127.0.0.1:1", events_url);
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

    const STREAM_BLOCK: &str = "a7ef03718c2b30b32828e1ee8e84b0506ff6a89fbcb3c4705eaebbfe9777c9bf";

    /// A `BlockAdded` event as NCTL (Casper 2.0) sends it, trimmed.
    fn block_added(height: u64, hash: &str) -> String {
        serde_json::json!({ "BlockAdded": { "block_hash": hash, "block": { "Version2": {
            "hash": hash, "header": { "height": height, "state_root_hash": "00".repeat(32) },
            "body": {} } } } })
        .to_string()
    }

    /// A node on a local port: `GET /events` is a stream that sends one `BlockAdded` of height 22
    /// and hash [STREAM_BLOCK] and then stays open; `chain_get_block` at height 22 answers
    /// `node_block` (`None`: the node has no such block).
    fn node(node_block: Option<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                std::thread::spawn(move || serve(connection, node_block));
            }
        });
        url
    }

    fn serve(mut connection: std::net::TcpStream, node_block: Option<&str>) {
        let mut reader = BufReader::new(connection.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap();
                }
            }
        }
        if line.starts_with("GET /events") {
            let _ = write!(
                connection,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n\
                 data:{{\"ApiVersion\":\"2.0.0\"}}\n\nid:1\ndata:{}\n\n",
                block_added(22, STREAM_BLOCK)
            );
            let _ = connection.flush();
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(request["method"], "chain_get_block");
        assert_eq!(request["params"]["block_identifier"]["Height"], 22);
        let answer = match node_block {
            Some(hash) => serde_json::json!({ "jsonrpc": "2.0", "id": request["id"],
                "result": { "api_version": "2.0.0", "block_with_signatures": { "proofs": [],
                    "block": { "Version2": { "hash": hash, "header": { "height": 22 } } } } } }),
            None => serde_json::json!({ "jsonrpc": "2.0", "id": request["id"],
                "error": { "code": -32001, "message": "No such block" } })
        }
        .to_string();
        let _ = write!(
            connection,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{answer}",
            answer.len()
        );
    }

    /// Watches the node's stream for a transaction that never comes, for at most `timeout`.
    fn wait(url: &str, grace: Duration, timeout: Duration) -> (LivenetError, Duration) {
        let configuration = configuration(url, &format!("{url}/events"));
        let mut watcher = TransactionWatcher::new(&configuration, timeout);
        watcher.network_check.grace = grace;
        let hash = TransactionHash::V1(TransactionV1Hash::from(Digest::from([7u8; 32])));
        let started = std::time::Instant::now();
        let result = crate::utils::block_on(async {
            watcher
                .start_watching()
                .await?
                .wait_for_transaction_hash(&hash)
                .await
        });
        match result {
            Ok(_) => panic!("the transaction never comes"),
            Err(e) => (e, started.elapsed())
        }
    }

    #[test]
    fn reads_the_block_of_a_block_added_event() {
        assert_eq!(
            added_block(&block_added(22, &STREAM_BLOCK.to_uppercase())),
            Some(AddedBlock {
                height: 22,
                hash: STREAM_BLOCK.to_string()
            })
        );
        assert_eq!(added_block(r#"{"ApiVersion":"2.0.0"}"#), None);
        assert_eq!(added_block(r#"{"TransactionProcessed":{}}"#), None);
    }

    #[test]
    fn a_stream_of_another_network_fails_at_its_first_block() {
        let url = node(Some(
            "ee00000000000000000000000000000000000000000000000000000000000000"
        ));
        let (error, waited) = wait(&url, Duration::from_secs(60), Duration::from_secs(60));
        match error {
            LivenetError::ClientError(message) => {
                assert!(
                    message.contains("is not from the network of the node"),
                    "{message}"
                );
                assert!(message.contains(STREAM_BLOCK), "{message}");
                assert!(message.contains(&"07".repeat(32)), "{message}");
            }
            other => panic!("unexpected {other:?}")
        }
        assert!(waited < Duration::from_secs(10), "{waited:?}");
    }

    #[test]
    fn a_stream_of_the_nodes_network_is_watched_until_the_timeout() {
        let url = node(Some(STREAM_BLOCK));
        let (error, waited) = wait(&url, Duration::ZERO, Duration::from_secs(2));
        match error {
            LivenetError::ExecutionError(message) => {
                assert_eq!(message, "Timeout waiting for transaction to be processed.")
            }
            other => panic!("unexpected {other:?}")
        }
        assert!(waited >= Duration::from_secs(2), "{waited:?}");
    }

    #[test]
    fn a_block_the_node_does_not_have_fails_after_the_grace_period() {
        let url = node(None);
        let (error, _) = wait(&url, Duration::ZERO, Duration::from_secs(60));
        match error {
            LivenetError::ClientError(message) => {
                assert!(
                    message.contains("or the node is far behind it"),
                    "{message}"
                )
            }
            other => panic!("unexpected {other:?}")
        }
        // Within the grace period, it waits on.
        let url = node(None);
        let (error, _) = wait(&url, Duration::from_secs(60), Duration::from_secs(2));
        assert!(
            matches!(error, LivenetError::ExecutionError(_)),
            "unexpected {error:?}"
        );
    }
}
