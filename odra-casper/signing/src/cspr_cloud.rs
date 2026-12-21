//! The CSPR.cloud awaiting transaction API as a [`SigningTransport`] (feature `cspr-cloud`).
//!
//! The first signer creates the awaiting transaction, the other signers add their approvals, and
//! CSPR.cloud sends the transaction to the network by itself once the approvals reach the
//! account's **`deployment`** threshold, which is what the node needs to accept it. CSPR.cloud
//! does not know what the session does: a transaction that needs more weight to execute, such as
//! a change of the account's keys or thresholds (`key_management`) when `key_management` is
//! above `deployment`, is sent as soon as the approvals reach `deployment` (possibly at creation)
//! and fails, the payment charged. Collect such signatures with [`crate::FileTransport`], or
//! through CSPR.cloud only when `key_management == deployment`. A `TransactionV1` goes to `/awaiting-transactions` as
//! `{"transaction": <TransactionV1>}` in the node's JSON (the `Version1` value of a serialized
//! `Transaction`, with `args`, `entry_point`, `scheduling` and `target` by name; CSPR.cloud
//! answers 500 to a bare `TransactionV1`, whose payload fields are raw bytes under `"0".."3"`),
//! a legacy `Deploy` to `/awaiting-deploys` as `{"deploy": <Deploy>}`; an approval is
//! `{"signer", "signature"}` on `<path>/<hash>/approvals`.
//! Both were checked on casper-test (odradev/odra#726); the V1 path is not in CSPR.cloud's public
//! docs yet. The API is not on CSPR.cloud's free tier.
//!
//! Nothing CSPR.cloud returns is trusted: a fetched transaction must have the requested hash and
//! every approval must verify. [`CsprCloudTransport::wait_for_execution`] reads the result from a
//! node, not from CSPR.cloud.

use std::{
    fmt, thread,
    time::{Duration, Instant}
};

use casper_types::{Approval, AsymmetricType, Deploy, Transaction, TransactionHash, TransactionV1};
use serde_json::{json, Value};

use crate::{
    signature::{verify_approval, verify_transaction},
    transport::hash_hex,
    Error, SigningTransport
};

/// The CSPR.cloud REST API of the Casper testnet.
pub const TESTNET_API: &str = "https://api.testnet.cspr.cloud";
/// The CSPR.cloud REST API of the Casper mainnet.
pub const MAINNET_API: &str = "https://api.cspr.cloud";
/// A public node of the Casper testnet, for [`CsprCloudTransport::wait_for_execution`].
pub const TESTNET_NODE: &str = "https://node.testnet.casper.network/rpc";
/// A public node of the Casper mainnet, for [`CsprCloudTransport::wait_for_execution`].
pub const MAINNET_NODE: &str = "https://node.mainnet.casper.network/rpc";

/// How long one HTTP request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// How much of an error response goes into [`Error::Http`].
const MAX_ERROR_BODY: usize = 500;

/// Keeps a transaction on CSPR.cloud while it is signed; CSPR.cloud sends it once it has enough
/// approvals.
pub struct CsprCloudTransport {
    api: String,
    node: String,
    token: String,
    poll_interval: Duration,
    agent: ureq::Agent
}

/// The access token is left out, so a transport can be logged.
impl fmt::Debug for CsprCloudTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CsprCloudTransport")
            .field("api", &self.api)
            .field("node", &self.node)
            .field("poll_interval", &self.poll_interval)
            .finish_non_exhaustive()
    }
}

/// How a transaction ended, as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Execution {
    /// Why it failed; `None` when it succeeded.
    pub error_message: Option<String>,
    /// The gas it consumed, in motes, as the node writes it.
    pub consumed: Option<String>
}

impl Execution {
    /// The transaction did what it was meant to.
    pub fn is_success(&self) -> bool {
        self.error_message.is_none()
    }
}

impl CsprCloudTransport {
    /// A transport over the CSPR.cloud API at `api` (e.g. [`TESTNET_API`]) with an access token,
    /// reading results from the node at `node` (e.g. [`TESTNET_NODE`]).
    pub fn new(api: impl Into<String>, node: impl Into<String>, token: impl Into<String>) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // Error responses are read and reported, not turned into a bare status code.
            .http_status_as_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build()
            .into();
        CsprCloudTransport {
            api: api.into().trim_end_matches('/').to_string(),
            node: node.into(),
            token: token.into(),
            poll_interval: Duration::from_secs(5),
            agent
        }
    }

    /// The transport for a chain: `casper-test` or `casper`.
    pub fn for_chain(chain_name: &str, token: impl Into<String>) -> Result<Self, Error> {
        match chain_name {
            "casper-test" => Ok(Self::new(TESTNET_API, TESTNET_NODE, token)),
            "casper" => Ok(Self::new(MAINNET_API, MAINNET_NODE, token)),
            other => Err(Error::UnsupportedChain(other.to_string()))
        }
    }

    /// Reads results from another node.
    pub fn with_node(mut self, node: impl Into<String>) -> Self {
        self.node = node.into();
        self
    }

    /// How often [`wait_for_execution`](Self::wait_for_execution) asks the node (default 5 s).
    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    /// The API this transport talks to.
    pub fn api(&self) -> &str {
        &self.api
    }

    /// The URL of a transaction on the API.
    pub fn url(&self, hash: &TransactionHash) -> String {
        format!("{}/{}", self.collection(hash), hash_hex(hash))
    }

    fn collection(&self, hash: &TransactionHash) -> String {
        match hash {
            TransactionHash::V1(_) => format!("{}/awaiting-transactions", self.api),
            TransactionHash::Deploy(_) => format!("{}/awaiting-deploys", self.api)
        }
    }

    /// POSTs `body` to the API; the body of a 2xx answer.
    fn post(&self, url: &str, body: &Value) -> Result<String, Error> {
        let response = self
            .agent
            .post(url)
            .header("Authorization", &self.token)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .send(body.to_string());
        read_answer(url, response)
    }

    /// GETs from the API; the body of a 2xx answer.
    fn get(&self, url: &str) -> Result<String, Error> {
        let response = self
            .agent
            .get(url)
            .header("Authorization", &self.token)
            .header("Accept", "application/json")
            .call();
        read_answer(url, response)
    }

    /// Waits until the node has executed the transaction and returns how it ended, or fails with
    /// [`Error::Timeout`] after `timeout`. CSPR.cloud sends the transaction once its approvals
    /// reach the account's `deployment` threshold; until then the node does not know it.
    pub fn wait_for_execution(
        &self,
        hash: &TransactionHash,
        timeout: Duration
    ) -> Result<Execution, Error> {
        let start = Instant::now();
        loop {
            if let Some(execution) = self.execution(hash)? {
                return Ok(execution);
            }
            if start.elapsed() >= timeout {
                return Err(Error::Timeout(*hash));
            }
            thread::sleep(self.poll_interval);
        }
    }

    /// How the transaction ended, if the node has executed it.
    pub fn execution(&self, hash: &TransactionHash) -> Result<Option<Execution>, Error> {
        let hash_param = match hash {
            TransactionHash::V1(_) => json!({ "Version1": hash_hex(hash) }),
            TransactionHash::Deploy(_) => json!({ "Deploy": hash_hex(hash) })
        };
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "info_get_transaction",
            "params": { "transaction_hash": hash_param, "finalized_approvals": false }
        });
        // A public node: the CSPR.cloud token is not sent to it.
        let response = self
            .agent
            .post(&self.node)
            .header("Content-Type", "application/json")
            .send(request.to_string());
        let text = read_answer(&self.node, response)?;
        parse_execution(&text).map_err(|reason| Error::UnexpectedResponse {
            url: self.node.clone(),
            reason
        })
    }
}

impl SigningTransport for CsprCloudTransport {
    /// Creates the awaiting transaction. It must carry at least one approval.
    fn publish(&self, transaction: &Transaction) -> Result<(), Error> {
        verify_transaction(transaction)?;
        let body = match transaction {
            Transaction::V1(_) => json!({ "transaction": v1_json(transaction)? }),
            Transaction::Deploy(deploy) => json!({ "deploy": deploy })
        };
        self.post(&self.collection(&transaction.hash()), &body)
            .map(|_| ())
    }

    fn add_approval(&self, hash: &TransactionHash, approval: Approval) -> Result<(), Error> {
        verify_approval(hash, &approval)?;
        let body = json!({
            "signer": approval.signer().to_hex(),
            "signature": approval.signature().to_hex()
        });
        self.post(&format!("{}/approvals", self.url(hash)), &body)
            .map(|_| ())
    }

    fn fetch(&self, hash: &TransactionHash) -> Result<Transaction, Error> {
        let url = self.url(hash);
        let text = match self.get(&url) {
            Err(Error::Http { status: 404, .. }) => return Err(Error::UnknownTransaction(*hash)),
            other => other?
        };
        let transaction = parse_awaiting(&text, hash)
            .map_err(|reason| Error::UnexpectedResponse { url, reason })?;
        verify_transaction(&transaction)?;
        Ok(transaction)
    }
}

/// A `TransactionV1` in the node's JSON. casper-types writes the readable payload only when it
/// serializes the whole `Transaction`; a bare `TransactionV1` keeps its fields as raw bytes.
fn v1_json(transaction: &Transaction) -> Result<Value, Error> {
    let mut value = serde_json::to_value(transaction)
        .map_err(|error| Error::Invalid(format!("cannot serialize the transaction: {error}")))?;
    Ok(value.get_mut("Version1").map(Value::take).unwrap_or(value))
}

/// The body of a 2xx answer; any other status is an [`Error::Http`] with the start of the body.
fn read_answer(
    url: &str,
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>
) -> Result<String, Error> {
    let network = |error: ureq::Error| Error::Network {
        url: url.to_string(),
        reason: error.to_string()
    };
    let mut response = response.map_err(network)?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(network)?;
    if (200..300).contains(&status) {
        return Ok(text);
    }
    let mut body: String = text.chars().take(MAX_ERROR_BODY).collect();
    if body.len() < text.len() {
        body.push('…');
    }
    Err(Error::Http {
        url: url.to_string(),
        status,
        body
    })
}

/// The transaction in a `GET <path>/<hash>` answer. The documented answer for a Deploy is
/// `{"deploy": {...}}`; CSPR.cloud answers a V1 with `{"data": <TransactionV1 in the node's
/// JSON>}`. A `data` or `transaction` wrapper, the `{"Version1": ...}` / `{"Deploy": ...}` forms
/// and a bare serde `TransactionV1` are read as well.
pub(crate) fn parse_awaiting(text: &str, hash: &TransactionHash) -> Result<Transaction, String> {
    let mut value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    // The node's JSON may carry `parsed` in its CLValues, which casper-types reads only with its
    // `json-schema` feature.
    crate::file::without_parsed(&mut value);
    if let Some(data) = value.get_mut("data") {
        value = data.take();
    }
    let key = match hash {
        TransactionHash::V1(_) => "transaction",
        TransactionHash::Deploy(_) => "deploy"
    };
    if let Some(inner) = value.get_mut(key) {
        value = inner.take();
    }
    let transaction = if value.get("Version1").is_some() || value.get("Deploy").is_some() {
        serde_json::from_value::<Transaction>(value).map_err(|error| error.to_string())?
    } else {
        match hash {
            // The node's JSON (what CSPR.cloud stores and returns), else the bare serde form.
            TransactionHash::V1(_) => {
                match serde_json::from_value::<Transaction>(json!({ "Version1": value.clone() })) {
                    Ok(transaction) => transaction,
                    // Report why the node's JSON did not parse, not why the raw form did not.
                    Err(error) => serde_json::from_value::<TransactionV1>(value)
                        .map(Transaction::V1)
                        .map_err(|_| format!("not a TransactionV1: {error}"))?
                }
            }
            TransactionHash::Deploy(_) => serde_json::from_value::<Deploy>(value)
                .map(Transaction::Deploy)
                .map_err(|error| format!("not a Deploy: {error}"))?
        }
    };
    if transaction.hash() != *hash {
        return Err(format!("it holds transaction {}", transaction.hash()));
    }
    Ok(transaction)
}

/// How an `info_get_transaction` answer says the transaction ended; `None` while the node does
/// not know the transaction or has not executed it.
pub(crate) fn parse_execution(text: &str) -> Result<Option<Execution>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if value.get("error").is_some() {
        // Most likely "No such transaction": CSPR.cloud has not sent it yet.
        return Ok(None);
    }
    let result = match value
        .get("result")
        .and_then(|result| result.get("execution_info"))
        .and_then(|info| info.get("execution_result"))
    {
        Some(result) if !result.is_null() => result,
        _ => return Ok(None)
    };
    // {"Version2": {error_message, consumed, ...}} on Casper 2.x; {"Version1": {"Success": {...}}
    // or {"Failure": {error_message, ...}}} for a transaction executed before 2.0.
    let (_, versioned) = result
        .as_object()
        .and_then(|object| object.iter().next())
        .ok_or_else(|| format!("unexpected execution_result {result}"))?;
    let outcome = match versioned.as_object() {
        Some(object)
            if object.len() == 1
                && (object.contains_key("Success") || object.contains_key("Failure")) =>
        {
            object.values().next().unwrap_or(versioned)
        }
        _ => versioned
    };
    let error_message = outcome
        .get("error_message")
        .and_then(Value::as_str)
        .map(str::to_string);
    let consumed =
        outcome
            .get("consumed")
            .or_else(|| outcome.get("cost"))
            .map(|value| match value {
                Value::String(text) => text.clone(),
                other => other.to_string()
            });
    let failed = versioned.get("Failure").is_some();
    Ok(Some(Execution {
        error_message: match (error_message, failed) {
            (None, true) => Some("failed".to_string()),
            (message, _) => message
        },
        consumed
    }))
}
