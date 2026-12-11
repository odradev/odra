//! The JSON-RPC transport of [CasperClient] and the HTTP clients it talks to the node with.
//!
//! `casper-client` sends its requests through a process-wide `reqwest::Client` that cannot carry
//! extra headers, and CSPR.cloud wants its access token in the `authorization` header of every
//! request, the event stream included (#903). The client sends the same JSON-RPC requests as
//! `casper-client` 5.0 (`lib/json_rpc/call.rs`) through a client of its own, with that header when
//! `CSPR_CLOUD_AUTH_TOKEN` is set, and returns `casper-client`'s result and error types.

use super::CasperClient;
use crate::casper_client::ENV_CSPR_CLOUD_AUTH_TOKEN;
use crate::error::LivenetError;
use casper_client::{Error, SuccessResponse};
use jsonrpc_lite::{JsonRpc, Params};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use reqwest::{Client, Url};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::time::Duration;

pub(crate) const PUT_TRANSACTION: &str = "account_put_transaction";
pub(crate) const GET_TRANSACTION: &str = "info_get_transaction";
pub(crate) const GET_DEPLOY: &str = "info_get_deploy";
pub(crate) const GET_NODE_STATUS: &str = "info_get_status";
pub(crate) const GET_CHAINSPEC: &str = "info_get_chainspec";
pub(crate) const GET_STATE_ROOT_HASH: &str = "chain_get_state_root_hash";
pub(crate) const GET_BLOCK: &str = "chain_get_block";
pub(crate) const GET_BALANCE: &str = "state_get_balance";
pub(crate) const GET_ACCOUNT: &str = "state_get_account_info";
pub(crate) const GET_DICTIONARY_ITEM: &str = "state_get_dictionary_item";
pub(crate) const GET_AUCTION_INFO: &str = "state_get_auction_info";
pub(crate) const QUERY_GLOBAL_STATE: &str = "query_global_state";

/// The params of the requests, as `casper-client` 5.0 serializes them (`rpcs/*/<method>.rs`).
pub(crate) mod params {
    use casper_client::rpcs::{AccountIdentifier, DictionaryItemIdentifier, GlobalStateIdentifier};
    use casper_types::{BlockHash, DeployHash, Digest, Key, Transaction, TransactionHash, URef};
    use serde_json::{json, Value};

    pub(crate) fn put_transaction(transaction: &Transaction) -> Option<Value> {
        Some(json!({ "transaction": transaction }))
    }

    pub(crate) fn get_transaction(transaction_hash: TransactionHash) -> Option<Value> {
        Some(json!({ "transaction_hash": transaction_hash, "finalized_approvals": true }))
    }

    pub(crate) fn get_block(block_hash: BlockHash) -> Option<Value> {
        Some(json!({ "block_identifier": { "Hash": block_hash } }))
    }

    pub(crate) fn get_deploy(deploy_hash: DeployHash) -> Option<Value> {
        Some(json!({ "deploy_hash": deploy_hash, "finalized_approvals": true }))
    }

    pub(crate) fn get_balance(state_root_hash: Digest, purse: URef) -> Option<Value> {
        Some(json!({ "state_root_hash": state_root_hash, "purse_uref": purse }))
    }

    /// The account at the tip of the chain.
    pub(crate) fn get_account(account_identifier: &AccountIdentifier) -> Option<Value> {
        Some(json!({ "account_identifier": account_identifier, "block_identifier": null }))
    }

    pub(crate) fn get_dictionary_item(
        state_root_hash: Digest,
        dictionary_identifier: &DictionaryItemIdentifier
    ) -> Option<Value> {
        Some(json!({
            "state_root_hash": state_root_hash,
            "dictionary_identifier": dictionary_identifier
        }))
    }

    pub(crate) fn query_global_state(
        state_identifier: &GlobalStateIdentifier,
        key: &Key,
        path: &[String]
    ) -> Option<Value> {
        Some(json!({
            "state_identifier": state_identifier,
            "key": key.to_formatted_string(),
            "path": path
        }))
    }
}

const RPC_API_PATH: &str = "rpc";
/// The JSON-RPC endpoint of the node: its address with `/rpc` added when missing.
pub(crate) fn rpc_url(node_address: &str) -> String {
    if node_address.ends_with(RPC_API_PATH) {
        node_address.to_string()
    } else {
        format!("{}/{}", node_address, RPC_API_PATH)
    }
}

/// The timeout of one JSON-RPC request, as in `casper-client`.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The headers every request to the node carries: `authorization: <token>` when a CSPR.cloud
/// token is set, none otherwise. Fails when the token cannot be sent as a header value.
pub(crate) fn auth_headers(token: Option<&str>) -> Result<HeaderMap, LivenetError> {
    let mut headers = HeaderMap::new();
    if let Some(token) = token {
        let mut value = HeaderValue::from_str(token.trim()).map_err(|_| {
            LivenetError::ClientError(format!(
                "{ENV_CSPR_CLOUD_AUTH_TOKEN} is not a valid HTTP header value"
            ))
        })?;
        // Kept out of `Debug` output and logs.
        value.set_sensitive(true);
        headers.insert(AUTHORIZATION, value);
    }
    Ok(headers)
}

/// The HTTP client of the JSON-RPC requests.
///
/// # Panics
///
/// When `token` is not a valid header value; `CasperClientConfiguration::from_env` refuses such a
/// token before.
pub(crate) fn rpc_http_client(token: Option<&str>) -> Client {
    http_client(token, Some(REQUEST_TIMEOUT))
}

/// The HTTP client of the event stream, which stays open: no request timeout.
///
/// # Panics
///
/// As [rpc_http_client].
pub(crate) fn events_http_client(token: Option<&str>) -> Client {
    http_client(token, None)
}

fn http_client(token: Option<&str>, timeout: Option<Duration>) -> Client {
    let headers = auth_headers(token).unwrap_or_else(|e| panic!("{e}"));
    let builder = Client::builder().default_headers(headers);
    let builder = match timeout {
        Some(timeout) => builder.timeout(timeout),
        None => builder
    };
    builder.build().expect("failed to initialize HTTP client")
}

impl CasperClient {
    /// Sends the JSON-RPC request `method` with `params` (a JSON object, or none) to the node and
    /// reads its result, with the same errors as `casper-client`.
    pub(crate) async fn rpc_call<R: DeserializeOwned>(
        &self,
        method: &'static str,
        params: Option<Value>
    ) -> Result<SuccessResponse<R>, Error> {
        let rpc_id = self.rpc_id_typed();
        let url = Url::parse(&rpc_url(self.configuration.node_address()))
            .map_err(|_| Error::FailedToParseNodeAddress)?;

        let rpc_request = match params {
            Some(Value::Object(params)) => {
                JsonRpc::request_with_params(&rpc_id, method, Params::Map(params))
            }
            Some(other) => panic!("JSON-RPC params of {method} should be a JSON map: {other}"),
            None => JsonRpc::request(&rpc_id, method)
        };

        let http_response = self
            .http
            .post(url)
            .json(&rpc_request)
            .send()
            .await
            .map_err(|error| Error::FailedToGetResponse {
                rpc_id: rpc_id.clone(),
                rpc_method: method,
                error
            })?;

        if let Err(error) = http_response.error_for_status_ref() {
            return Err(Error::ResponseIsHttpError {
                rpc_id: rpc_id.clone(),
                rpc_method: method,
                error
            });
        }

        let rpc_response: JsonRpc =
            http_response
                .json()
                .await
                .map_err(|error| Error::FailedToParseResponse {
                    rpc_id: rpc_id.clone(),
                    rpc_method: method,
                    error
                })?;

        let response_kind = match &rpc_response {
            JsonRpc::Request(_) => "Request",
            JsonRpc::Notification(_) => "Notification",
            JsonRpc::Success(_) => "Success",
            JsonRpc::Error(_) => "Error"
        };

        if let Some(json_value) = rpc_response.get_result().cloned() {
            let result =
                serde_json::from_value(json_value).map_err(|err| Error::InvalidRpcResponse {
                    rpc_id: rpc_id.clone(),
                    rpc_method: method,
                    response_kind,
                    response: json!(rpc_response),
                    source: Some(err)
                })?;
            return Ok(SuccessResponse::new(rpc_id, result));
        }

        if let Some(error) = rpc_response.get_error().cloned() {
            return Err(Error::ResponseIsRpcError {
                rpc_id,
                rpc_method: method,
                error
            });
        }

        Err(Error::InvalidRpcResponse {
            rpc_id,
            rpc_method: method,
            response_kind,
            response: json!(rpc_response),
            source: None
        })
    }
}

#[cfg(test)]
mod tests {
    //! A local socket plays the node: it records every request and answers all of them the same
    //! way. Nothing reaches a real node.
    use super::*;
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::transaction_watcher::TransactionWatcher;
    use crate::utils::{block_on, RateLimited};
    use casper_client::cli::TransactionV1Builder;
    use casper_client::rpcs::{AccountIdentifier, DictionaryItemIdentifier, GlobalStateIdentifier};
    use casper_client::{JsonRpcId, Verbosity};
    use casper_types::{
        AccessRights, DeployHash, Digest, Key, PricingMode, PublicKey, SecretKey, Timestamp,
        Transaction, TransactionHash, TransferTarget, URef, U512
    };
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const TOKEN: &str = "0b4c1d2e-test-token";

    /// A request the node got: `METHOD /path`, its headers (names in lower case) and its body.
    #[derive(Clone, Debug)]
    struct Request {
        line: String,
        headers: Vec<(String, String)>,
        body: String
    }

    impl Request {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        }

        fn json(&self) -> Value {
            serde_json::from_str(&self.body).unwrap()
        }
    }

    struct Node {
        url: String,
        requests: Arc<Mutex<Vec<Request>>>
    }

    impl Node {
        /// Answers every request with `status`, `content_type` and `body`, then closes it.
        fn start(status: &'static str, content_type: &'static str, body: &'static str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let log = requests.clone();
            std::thread::spawn(move || {
                for mut connection in listener.incoming().flatten() {
                    let mut reader = BufReader::new(connection.try_clone().unwrap());
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let mut headers = Vec::new();
                    loop {
                        let mut header = String::new();
                        reader.read_line(&mut header).unwrap();
                        if header.trim().is_empty() {
                            break;
                        }
                        let (name, value) = header.split_once(':').unwrap();
                        headers.push((name.trim().to_lowercase(), value.trim().to_string()));
                    }
                    let length = headers
                        .iter()
                        .find(|(n, _)| n == "content-length")
                        .map_or(0, |(_, v)| v.parse().unwrap());
                    let mut request_body = vec![0; length];
                    reader.read_exact(&mut request_body).unwrap();
                    let line: Vec<&str> = line.split_whitespace().take(2).collect();
                    log.lock().unwrap().push(Request {
                        line: line.join(" "),
                        headers,
                        body: String::from_utf8(request_body).unwrap()
                    });
                    let _ = write!(
                        connection,
                        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
                         Connection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
            Self { url, requests }
        }

        /// A node that answers every JSON-RPC request with an error.
        fn failing() -> Self {
            Self::start(
                "200 OK",
                "application/json",
                r#"{"jsonrpc":"2.0","id":"1","error":{"code":-32000,"message":"test"}}"#
            )
        }

        fn requests(&self) -> Vec<Request> {
            self.requests.lock().unwrap().clone()
        }

        fn last(&self) -> Request {
            self.requests().pop().expect("no request reached the node")
        }

        fn configuration(&self, token: Option<&str>) -> CasperClientConfiguration {
            CasperClientConfiguration {
                node_address: self.url.clone(),
                events_url: format!("{}/events", self.url),
                chain_name: "casper-net-1".to_string(),
                secret_keys: vec![SecretKey::ed25519_from_bytes([7; 32]).unwrap()],
                secret_key_paths: vec![],
                cspr_cloud_auth_token: token.map(String::from),
                gas_price_tolerance: 1,
                ttl: 300,
                state_root_hash: None,
                account: None,
                signing_transport: Default::default()
            }
        }

        fn client(&self, token: Option<&str>) -> CasperClient {
            CasperClient::new(self.configuration(token))
        }
    }

    #[test]
    fn requests_carry_the_cspr_cloud_token() {
        let node = Node::failing();
        let client = node.client(Some(TOKEN));
        let _ = block_on(client.rpc_call::<Value>(GET_NODE_STATUS, None));
        let request = node.last();
        assert_eq!(request.line, "POST /rpc");
        assert_eq!(request.header("authorization"), Some(TOKEN));
    }

    #[test]
    fn without_a_token_there_is_no_authorization_header() {
        let node = Node::failing();
        let client = node.client(None);
        let _ = block_on(client.rpc_call::<Value>(GET_NODE_STATUS, None));
        assert_eq!(node.last().header("authorization"), None);
    }

    #[test]
    fn the_event_stream_carries_the_cspr_cloud_token() {
        // The stream opens and ends at once: the watch fails, the request was made.
        let node = Node::start("200 OK", "text/event-stream", "");
        for token in [Some(TOKEN), None] {
            let watcher =
                TransactionWatcher::new(&node.configuration(token), Duration::from_secs(5));
            let _ = block_on(async {
                let watch = watcher.start_watching().await?;
                watch
                    .wait_for_transaction_hash(&TransactionHash::from_raw([1; 32]))
                    .await
            });
            let request = node.last();
            assert_eq!(request.line, "GET /events");
            assert_eq!(request.header("authorization"), token);
        }
    }

    #[test]
    fn a_token_that_is_not_a_header_value_is_refused() {
        match auth_headers(Some("line\nbreak")) {
            Err(LivenetError::ClientError(message)) => assert_eq!(
                message,
                "CSPR_CLOUD_AUTH_TOKEN is not a valid HTTP header value"
            ),
            other => panic!("unexpected {other:?}")
        }
        assert!(auth_headers(None).unwrap().is_empty());
    }

    #[test]
    fn the_result_of_a_request_is_read() {
        let node = Node::start(
            "200 OK",
            "application/json",
            r#"{"jsonrpc":"2.0","id":"1","result":{"answer":42}}"#
        );
        let response = block_on(node.client(None).rpc_call::<Value>(GET_NODE_STATUS, None));
        assert_eq!(response.unwrap().result, json!({ "answer": 42 }));
    }

    #[test]
    fn errors_are_those_of_casper_client() {
        let node = Node::failing();
        match block_on(node.client(None).rpc_call::<Value>(GET_NODE_STATUS, None)) {
            Err(Error::ResponseIsRpcError {
                rpc_method, error, ..
            }) => {
                assert_eq!(rpc_method, GET_NODE_STATUS);
                assert_eq!(error.code, -32000);
            }
            other => panic!("unexpected {other:?}")
        }

        let throttled = Node::start("429 Too Many Requests", "text/plain", "slow down");
        match block_on(
            throttled
                .client(None)
                .rpc_call::<Value>(GET_NODE_STATUS, None)
        ) {
            Err(e @ Error::ResponseIsHttpError { .. }) => assert!(e.is_rate_limited()),
            other => panic!("unexpected {other:?}")
        }
    }

    fn transaction() -> Transaction {
        let secret_key = SecretKey::ed25519_from_bytes([7; 32]).unwrap();
        let target = TransferTarget::PublicKey(PublicKey::from(&secret_key));
        Transaction::V1(
            TransactionV1Builder::new_transfer(U512::from(2_500_000_000u64), None, target, None)
                .unwrap()
                .with_chain_name("casper-net-1")
                .with_pricing_mode(PricingMode::PaymentLimited {
                    payment_amount: 100_000_000,
                    gas_price_tolerance: 1,
                    standard_payment: true
                })
                .with_timestamp(Timestamp::from(1_000))
                .with_secret_key(&secret_key)
                .build()
                .unwrap()
        )
    }

    /// Every request the client sends has the body `casper-client` 5.0 sends for it.
    #[test]
    fn requests_are_the_ones_casper_client_sends() {
        let node = Node::failing();
        let client = node.client(None);
        let url = node.url.as_str();
        let id = || JsonRpcId::String("1".to_string());
        let low = Verbosity::Low;
        let digest = Digest::hash(b"state");
        let purse = URef::new([3; 32], AccessRights::READ_ADD_WRITE);
        let public_key = PublicKey::from(&SecretKey::ed25519_from_bytes([7; 32]).unwrap());
        let account = AccountIdentifier::PublicKey(public_key);
        let dictionary = DictionaryItemIdentifier::new_from_contract_info(
            [4; 32],
            "state".to_string(),
            "item".to_string()
        );
        let state = GlobalStateIdentifier::StateRootHash(digest);
        let key = Key::Hash([5; 32]);
        let path = vec!["a".to_string(), "b".to_string()];
        let transaction_hash = TransactionHash::from_raw([6; 32]);
        let deploy_hash = DeployHash::new(Digest::hash(b"deploy"));

        let mut expected = vec![];
        let mut sent = vec![];
        let mut compare = |method: &'static str, theirs: Value| {
            expected.push((method, theirs));
            sent.push(node.last().json());
        };

        block_on(async {
            let _ = casper_client::put_transaction(id(), url, low, transaction()).await;
            let theirs = node.last().json();
            let _ = client
                .rpc_call::<Value>(PUT_TRANSACTION, params::put_transaction(&transaction()))
                .await;
            compare(PUT_TRANSACTION, theirs);

            let _ = casper_client::get_transaction(id(), url, low, transaction_hash, true).await;
            let theirs = node.last().json();
            let _ = client
                .rpc_call::<Value>(GET_TRANSACTION, params::get_transaction(transaction_hash))
                .await;
            compare(GET_TRANSACTION, theirs);

            let _ = casper_client::get_deploy(id(), url, low, deploy_hash, true).await;
            let theirs = node.last().json();
            let _ = client
                .rpc_call::<Value>(GET_DEPLOY, params::get_deploy(deploy_hash))
                .await;
            compare(GET_DEPLOY, theirs);

            let _ = casper_client::get_balance(id(), url, low, digest, purse).await;
            let theirs = node.last().json();
            let _ = client
                .rpc_call::<Value>(GET_BALANCE, params::get_balance(digest, purse))
                .await;
            compare(GET_BALANCE, theirs);

            let _ = casper_client::get_account(id(), url, low, None, account.clone()).await;
            let theirs = node.last().json();
            let _ = client
                .rpc_call::<Value>(GET_ACCOUNT, params::get_account(&account))
                .await;
            compare(GET_ACCOUNT, theirs);

            let _ = casper_client::get_dictionary_item(id(), url, low, digest, dictionary.clone())
                .await;
            let theirs = node.last().json();
            let _ = client
                .rpc_call::<Value>(
                    GET_DICTIONARY_ITEM,
                    params::get_dictionary_item(digest, &dictionary)
                )
                .await;
            compare(GET_DICTIONARY_ITEM, theirs);

            let _ =
                casper_client::query_global_state(id(), url, low, state, key, path.clone()).await;
            let theirs = node.last().json();
            let _ = client
                .rpc_call::<Value>(
                    QUERY_GLOBAL_STATE,
                    params::query_global_state(&state, &key, &path)
                )
                .await;
            compare(QUERY_GLOBAL_STATE, theirs);

            let _ = casper_client::get_auction_info(id(), url, low, None).await;
            let theirs = node.last().json();
            let _ = client.rpc_call::<Value>(GET_AUCTION_INFO, None).await;
            compare(GET_AUCTION_INFO, theirs);

            let _ = casper_client::get_node_status(id(), url, low).await;
            let theirs = node.last().json();
            let _ = client.rpc_call::<Value>(GET_NODE_STATUS, None).await;
            compare(GET_NODE_STATUS, theirs);

            let _ = casper_client::get_state_root_hash(id(), url, low, None).await;
            let theirs = node.last().json();
            let _ = client.rpc_call::<Value>(GET_STATE_ROOT_HASH, None).await;
            compare(GET_STATE_ROOT_HASH, theirs);

            let _ = casper_client::get_chainspec(id(), url, low).await;
            let theirs = node.last().json();
            let _ = client.rpc_call::<Value>(GET_CHAINSPEC, None).await;
            compare(GET_CHAINSPEC, theirs);
        });

        assert_eq!(node.requests().len(), 22);
        for ((method, theirs), ours) in expected.into_iter().zip(sent) {
            assert_eq!(theirs["method"], method);
            assert_eq!(ours, theirs, "{method}");
        }
    }
}
