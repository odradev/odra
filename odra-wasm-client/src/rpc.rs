//! The JSON-RPC transport of [OdraWasmClient](crate::OdraWasmClient).
//!
//! `casper-client` sends its requests through a process-wide `reqwest::Client` that cannot carry
//! extra headers, and the CSPR.cloud endpoints (also through CSPR.click's proxy to them) want an
//! `Authorization` header (#927). The client sends the same JSON-RPC requests as `casper-client`
//! 5.0 (`lib/json_rpc/call.rs`), with the headers set for the endpoint, and returns
//! `casper-client`'s result and error types.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use casper_client::{Error, JsonRpcId, SuccessResponse};
use jsonrpc_lite::{JsonRpc, Params};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Url};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

pub(crate) const GET_STATE_ROOT_HASH: &str = "chain_get_state_root_hash";
pub(crate) const QUERY_GLOBAL_STATE: &str = "query_global_state";
pub(crate) const GET_BALANCE: &str = "state_get_balance";
pub(crate) const SPECULATIVE_EXEC: &str = "speculative_exec";

/// The params of the requests, as `casper-client` 5.0 serializes them (`rpcs/*/<method>.rs`).
pub(crate) mod params {
    use casper_client::rpcs::GlobalStateIdentifier;
    use casper_types::{Deploy, Digest, Key, URef};
    use serde_json::{json, Value};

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

    pub(crate) fn get_balance(state_root_hash: Digest, purse: URef) -> Option<Value> {
        Some(json!({ "state_root_hash": state_root_hash, "purse_uref": purse }))
    }

    pub(crate) fn speculative_exec(deploy: &Deploy) -> Option<Value> {
        Some(json!({ "deploy": deploy }))
    }
}

const RPC_API_PATH: &str = "rpc";

/// A JSON-RPC endpoint: the node's address and the headers every request to it carries.
///
/// The headers are shared by the clones of the client (each generated contract client holds its
/// own clone), so headers set after the contract clients were made reach them too.
#[derive(Clone, Debug)]
pub(crate) struct Endpoint {
    address: String,
    headers: Arc<Mutex<HeaderMap>>
}

impl Endpoint {
    pub(crate) fn new(address: String) -> Self {
        Self {
            address,
            headers: Arc::new(Mutex::new(HeaderMap::new()))
        }
    }

    /// Replaces the headers of the endpoint; an empty map removes them all. Nothing changes when a
    /// name or a value cannot be sent in an HTTP header.
    pub(crate) fn set_headers(&self, headers: BTreeMap<String, String>) -> Result<(), String> {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            let name = HeaderName::from_bytes(name.trim().as_bytes())
                .map_err(|_| format!("'{name}' is not a valid HTTP header name"))?;
            let mut value = HeaderValue::from_str(value.trim())
                .map_err(|_| format!("the value of the header '{name}' is not valid in HTTP"))?;
            // A token: kept out of `Debug` output.
            value.set_sensitive(true);
            map.insert(name, value);
        }
        *self.headers.lock().unwrap() = map;
        Ok(())
    }

    fn headers(&self) -> HeaderMap {
        self.headers.lock().unwrap().clone()
    }

    /// Sends the JSON-RPC request `method` with `params` (a JSON object, or none) and reads its
    /// result, with the same errors as `casper-client`.
    pub(crate) async fn call<R: DeserializeOwned>(
        &self,
        rpc_id: JsonRpcId,
        method: &'static str,
        params: Option<Value>
    ) -> Result<SuccessResponse<R>, Error> {
        let url = if self.address.ends_with(RPC_API_PATH) {
            self.address.clone()
        } else {
            format!("{}/{}", self.address, RPC_API_PATH)
        };
        let url = Url::parse(&url).map_err(|_| Error::FailedToParseNodeAddress)?;
        let rpc_request = match params {
            Some(Value::Object(params)) => {
                JsonRpc::request_with_params(&rpc_id, method, Params::Map(params))
            }
            Some(other) => panic!("JSON-RPC params of {method} should be a JSON map: {other}"),
            None => JsonRpc::request(&rpc_id, method)
        };

        let http_response = http_client()
            .post(url)
            .headers(self.headers())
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

/// One HTTP client for every request, so connections are pooled; the headers go on each request.
fn http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .build()
            .expect("failed to initialize HTTP client")
    })
}

#[cfg(test)]
mod tests {
    //! A local socket plays the node: it records every request and answers all of them the same
    //! way. Nothing reaches a real node.
    use super::*;
    use casper_client::rpcs::results::GetStateRootHashResult;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    const TOKEN: &str = "0b4c1d2e-test-token";

    /// A request the node got: `METHOD /path`, its headers (names in lower case) and its body.
    #[derive(Clone, Debug)]
    struct Request {
        line: String,
        headers: Vec<(String, String)>,
        body: Value
    }

    impl Request {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        }
    }

    /// A node on a local port answering every request with `status` and `answer`.
    fn node(status: &'static str, answer: &'static str) -> (String, Arc<Mutex<Vec<Request>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(vec![]));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut headers = vec![];
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':') {
                        let name = name.trim().to_lowercase();
                        if name == "content-length" {
                            length = value.trim().parse().unwrap();
                        }
                        headers.push((name, value.trim().to_string()));
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                seen.lock().unwrap().push(Request {
                    line: line.trim().to_string(),
                    headers,
                    body: serde_json::from_slice(&body).unwrap()
                });
                let mut stream = stream;
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });
        (address, requests)
    }

    const STATE_ROOT_HASH: &str = r#"{"jsonrpc":"2.0","id":"1","result":{"api_version":"2.0.0","state_root_hash":"0101010101010101010101010101010101010101010101010101010101010101"}}"#;

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[allow(clippy::result_large_err)] // casper-client's error type, as `call` returns it
    fn state_root_hash(endpoint: &Endpoint) -> Result<GetStateRootHashResult, Error> {
        block_on(endpoint.call::<GetStateRootHashResult>(
            JsonRpcId::String("1".into()),
            GET_STATE_ROOT_HASH,
            None
        ))
        .map(|response| response.result)
    }

    #[test]
    fn requests_carry_the_headers_set_for_the_endpoint() {
        let (address, requests) = node("200 OK", STATE_ROOT_HASH);
        let endpoint = Endpoint::new(address);
        let clone = endpoint.clone();
        // Set after the clone was made: a contract client made earlier sends it too.
        endpoint
            .set_headers(BTreeMap::from([("Authorization".into(), TOKEN.into())]))
            .unwrap();

        let result = state_root_hash(&clone).unwrap();
        assert!(result.state_root_hash.is_some());

        let request = requests.lock().unwrap()[0].clone();
        assert_eq!(request.line, "POST /rpc HTTP/1.1");
        assert_eq!(request.header("authorization"), Some(TOKEN));
        // The same JSON-RPC request as casper-client's: no params for the latest state root hash.
        assert_eq!(request.body["method"], GET_STATE_ROOT_HASH);
        assert_eq!(request.body["id"], "1");
        assert!(request.body.get("params").is_none());
    }

    #[test]
    fn without_headers_a_request_has_no_authorization() {
        let (address, requests) = node("200 OK", STATE_ROOT_HASH);
        let endpoint = Endpoint::new(format!("{address}/rpc"));
        endpoint
            .set_headers(BTreeMap::from([("Authorization".into(), TOKEN.into())]))
            .unwrap();
        endpoint.set_headers(BTreeMap::new()).unwrap();

        state_root_hash(&endpoint).unwrap();
        let request = requests.lock().unwrap()[0].clone();
        assert_eq!(request.line, "POST /rpc HTTP/1.1");
        assert_eq!(request.header("authorization"), None);
    }

    #[test]
    fn an_invalid_header_changes_nothing() {
        let endpoint = Endpoint::new("http://localhost:1".into());
        endpoint
            .set_headers(BTreeMap::from([("Authorization".into(), TOKEN.into())]))
            .unwrap();
        assert!(endpoint
            .set_headers(BTreeMap::from([("Bad Name".into(), "x".into())]))
            .is_err());
        assert!(endpoint
            .set_headers(BTreeMap::from([("Authorization".into(), "a\nb".into())]))
            .is_err());
        assert_eq!(endpoint.headers().get("authorization").unwrap(), TOKEN);
    }

    #[test]
    fn errors_are_casper_clients() {
        let (address, _) = node(
            "401 Unauthorized",
            r#"{"message":"authorization is not provided"}"#
        );
        assert!(matches!(
            state_root_hash(&Endpoint::new(address)),
            Err(Error::ResponseIsHttpError { .. })
        ));

        let (address, _) = node(
            "200 OK",
            r#"{"jsonrpc":"2.0","id":"1","error":{"code":-32601,"message":"Method not found"}}"#
        );
        assert!(matches!(
            state_root_hash(&Endpoint::new(address)),
            Err(Error::ResponseIsRpcError { .. })
        ));
    }

    #[test]
    fn params_are_casper_clients() {
        use casper_client::rpcs::GlobalStateIdentifier;
        use casper_types::{AccessRights, Digest, Key, URef};

        let digest = Digest::hash(b"state");
        let query = params::query_global_state(
            &GlobalStateIdentifier::StateRootHash(digest),
            &Key::Hash([2; 32]),
            &[]
        )
        .unwrap();
        assert_eq!(
            query["state_identifier"],
            json!({ "StateRootHash": digest })
        );
        assert_eq!(query["key"], Key::Hash([2; 32]).to_formatted_string());
        assert_eq!(query["path"], json!([]));

        let purse = URef::new([3; 32], AccessRights::READ_ADD_WRITE);
        let balance = params::get_balance(digest, purse).unwrap();
        assert_eq!(balance["state_root_hash"], json!(digest));
        assert_eq!(balance["purse_uref"], purse.to_formatted_string());
    }
}
