//! Transaction watcher for monitoring Casper network events.

mod event_matcher;

pub use event_matcher::ProcessedTransaction;

use crate::casper_client::configuration::CasperClientConfiguration;
use crate::casper_client::rpc::events_http_client;
use crate::error::LivenetError;
use crate::log;
use casper_types::TransactionHash;
use futures_util::StreamExt;
use reqwest_eventsource::{Error as EventSourceError, Event, EventSource};
use std::time::Duration;

/// How long [TransactionWatcher::start_watching] waits for the event stream to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Monitors the Casper network event stream for transaction processing events.
pub struct TransactionWatcher {
    events_url: String,
    timeout: Duration,
    connect_timeout: Duration,
    /// The HTTP client of the stream, with the CSPR.cloud token if one is set.
    client: reqwest::Client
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
            client: events_http_client(cfg.cspr_cloud_auth_token.as_deref())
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
                    timeout: self.timeout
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
    timeout: Duration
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
            Self::monitor_events_until_found(self.es, &transaction_hash_str)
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
        transaction_hash: &str
    ) -> Result<ProcessedTransaction, LivenetError> {
        log::debug("[WATCHER] Monitoring stream for events...");

        let mut event_count = 0;
        while let Some(event) = es.next().await {
            match event {
                // (Re)connection notice — nothing to match.
                Ok(Event::Open) => {}
                Ok(Event::Message(msg)) => {
                    event_count += 1;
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
}
