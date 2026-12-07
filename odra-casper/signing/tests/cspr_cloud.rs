//! The CSPR.cloud transport against a local HTTP server that plays CSPR.cloud and a node, and
//! one ignored test against the real testnet API (`live_testnet_multisig_transfer`).

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration
};

use casper_types::{
    account::AccountHash, AsymmetricType, InitiatorAddr, PublicKey, SecretKey, TimeDiff, Timestamp,
    Transaction
};
use odra_casper_signing::{
    build::{unsigned_transfer_deploy, unsigned_transfer_v1, Header},
    cspr_cloud::{CsprCloudTransport, Execution},
    merge, sign, Error, SigningTransport
};
use serde_json::{json, Value};

const TOKEN: &str = "00000000-test-token-0000-000000000000";

/// One request the server got.
#[derive(Debug, Clone)]
struct Request {
    method: String,
    path: String,
    authorization: Option<String>,
    body: String
}

impl Request {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

/// A local HTTP server that answers each request with the next canned `(status, body)` and
/// records what it got.
struct Server {
    url: String,
    requests: Arc<Mutex<Vec<Request>>>
}

impl Server {
    fn start(answers: Vec<(u16, String)>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        let mut answers: VecDeque<_> = answers.into();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Some((status, body)) = answers.pop_front() else {
                    return;
                };
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_string();
                let path = parts.next().unwrap_or_default().to_string();
                let (mut length, mut authorization) = (0, None);
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let header = header.trim_end();
                    if header.is_empty() {
                        break;
                    }
                    let (name, value) = header.split_once(':').unwrap();
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => length = value.trim().parse().unwrap(),
                        "authorization" => authorization = Some(value.trim().to_string()),
                        _ => {}
                    }
                }
                let mut request_body = vec![0; length];
                reader.read_exact(&mut request_body).unwrap();
                recorded.lock().unwrap().push(Request {
                    method,
                    path,
                    authorization,
                    body: String::from_utf8(request_body).unwrap()
                });
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        Server { url, requests }
    }

    fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

fn key(n: u8) -> SecretKey {
    SecretKey::ed25519_from_bytes([n; 32]).unwrap()
}

fn account_of(key: &SecretKey) -> AccountHash {
    PublicKey::from(key).to_account_hash()
}

fn header() -> Header {
    Header {
        chain_name: "casper-test".to_string(),
        timestamp: Timestamp::from(1_800_000_000_000),
        ttl: TimeDiff::from_seconds(1800),
        payment: 100_000_000
    }
}

/// A V1 transfer from key 1's account, signed by key 1.
fn v1() -> Transaction {
    let unsigned = unsigned_transfer_v1(
        header(),
        InitiatorAddr::AccountHash(account_of(&key(1))),
        account_of(&key(2)),
        2_500_000_000u64.into(),
        None
    )
    .unwrap();
    merge(unsigned.clone(), [sign(&unsigned, &key(1))]).unwrap()
}

/// A Deploy transfer from key 1's account, signed by key 1.
fn deploy() -> Transaction {
    let unsigned = unsigned_transfer_deploy(
        header(),
        PublicKey::from(&key(1)),
        account_of(&key(2)),
        2_500_000_000u64.into(),
        None
    )
    .unwrap();
    merge(unsigned.clone(), [sign(&unsigned, &key(1))]).unwrap()
}

fn transport(api: &Server) -> CsprCloudTransport {
    CsprCloudTransport::new(&api.url, "http://127.0.0.1:9/unused", TOKEN)
}

fn created() -> (u16, String) {
    (201, r#"{"data":true}"#.to_string())
}

/// A `TransactionV1` in the node's JSON, as CSPR.cloud takes and returns it.
fn node_json(transaction: &Transaction) -> serde_json::Value {
    serde_json::to_value(transaction).unwrap()["Version1"].clone()
}

fn hex(transaction: &Transaction) -> String {
    let url = CsprCloudTransport::new("", "", "").url(&transaction.hash());
    url.rsplit('/').next().unwrap().to_string()
}

#[test]
fn a_v1_is_created_on_awaiting_transactions() {
    let api = Server::start(vec![created()]);
    let transaction = v1();
    transport(&api).publish(&transaction).unwrap();
    let requests = api.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/awaiting-transactions");
    assert_eq!(requests[0].authorization.as_deref(), Some(TOKEN));
    // {"transaction": <TransactionV1 in the node's JSON>}: the body CSPR.cloud takes. A bare
    // serde TransactionV1 (payload fields as raw bytes under "0".."3") gets a 500.
    let body = requests[0].json();
    assert_eq!(body, json!({ "transaction": node_json(&transaction) }));
    let fields = &body["transaction"]["payload"]["fields"];
    for name in ["args", "entry_point", "scheduling", "target"] {
        assert!(fields.get(name).is_some(), "no {name} in {fields}");
    }
    assert!(fields.get("0").is_none(), "raw fields in {fields}");
}

#[test]
fn a_deploy_is_created_on_awaiting_deploys() {
    let api = Server::start(vec![created()]);
    let transaction = deploy();
    transport(&api).publish(&transaction).unwrap();
    let requests = api.requests();
    assert_eq!(requests[0].path, "/awaiting-deploys");
    let Transaction::Deploy(inner) = &transaction else {
        unreachable!()
    };
    assert_eq!(requests[0].json(), json!({ "deploy": inner }));
}

#[test]
fn an_approval_is_posted_as_signer_and_signature() {
    let api = Server::start(vec![created()]);
    let transaction = v1();
    let approval = sign(&transaction, &key(2));
    transport(&api)
        .add_approval(&transaction.hash(), approval.clone())
        .unwrap();
    let requests = api.requests();
    assert_eq!(
        requests[0].path,
        format!("/awaiting-transactions/{}/approvals", hex(&transaction))
    );
    assert_eq!(
        requests[0].json(),
        json!({
            "signer": approval.signer().to_hex(),
            "signature": approval.signature().to_hex()
        })
    );
}

#[test]
fn a_bad_approval_is_refused_before_any_request() {
    let api = Server::start(vec![created()]);
    let transaction = v1();
    // A signature of another transaction.
    let approval = sign(&deploy(), &key(2));
    assert!(matches!(
        transport(&api).add_approval(&transaction.hash(), approval),
        Err(Error::BadSignature(_))
    ));
    assert!(api.requests().is_empty());
}

#[test]
fn fetch_reads_a_transaction_whose_values_carry_parsed() {
    // The node's JSON as a node or odra-cli (casper-types with json-schema) writes it.
    let transaction = merge(v1(), [sign(&v1(), &key(2))]).unwrap();
    let mut json = node_json(&transaction);
    let mut added = 0;
    if let Some(args) = json["payload"]["fields"]["args"]["Named"].as_array_mut() {
        for arg in args {
            arg[1]["parsed"] = json!("x");
            added += 1;
        }
    }
    assert!(added > 0, "{json}");
    let api = Server::start(vec![(200, json!({ "data": json }).to_string())]);
    assert_eq!(
        transport(&api).fetch(&transaction.hash()).unwrap(),
        transaction
    );
}

#[test]
fn fetch_reads_the_transaction_with_its_approvals() {
    let transaction = merge(v1(), [sign(&v1(), &key(2))]).unwrap();
    let deploy = deploy();
    let Transaction::V1(inner) = &transaction else {
        unreachable!()
    };
    let Transaction::Deploy(deploy_inner) = &deploy else {
        unreachable!()
    };
    let api = Server::start(vec![
        // CSPR.cloud's answer for a V1 on casper-test.
        (200, json!({ "data": node_json(&transaction) }).to_string()),
        (
            200,
            json!({ "transaction": node_json(&transaction) }).to_string()
        ),
        // The bare serde form is still read.
        (200, json!({ "transaction": inner }).to_string()),
        (200, json!({ "data": { "transaction": inner } }).to_string()),
        (200, json!({ "data": transaction }).to_string()),
        // The documented answer for a Deploy.
        (200, json!({ "deploy": deploy_inner }).to_string()),
    ]);
    let transport = transport(&api);
    for _ in 0..5 {
        let fetched = transport.fetch(&transaction.hash()).unwrap();
        assert_eq!(fetched, transaction);
        assert_eq!(fetched.approvals().len(), 2);
    }
    assert_eq!(transport.fetch(&deploy.hash()).unwrap(), deploy);
    let requests = api.requests();
    assert_eq!(requests[0].method, "GET");
    assert_eq!(
        requests[0].path,
        format!("/awaiting-transactions/{}", hex(&transaction))
    );
    assert_eq!(
        requests[5].path,
        format!("/awaiting-deploys/{}", hex(&deploy))
    );
    assert_eq!(requests[5].authorization.as_deref(), Some(TOKEN));
}

#[test]
fn fetch_trusts_nothing_it_gets() {
    let transaction = v1();
    // Another transaction than the one asked for.
    let Transaction::V1(other) = v1_with_amount(3_000_000_000) else {
        unreachable!()
    };
    // The right transaction with a forged approval: key 2's signature of another transaction.
    let Transaction::V1(mut forged) = transaction.clone() else {
        unreachable!()
    };
    let mut forged_json = serde_json::to_value(&forged).unwrap();
    let foreign = sign(&deploy(), &key(2));
    forged_json["approvals"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "signer": foreign.signer(), "signature": foreign.signature() }));
    forged = serde_json::from_value(forged_json).unwrap();
    let api = Server::start(vec![
        (200, json!({ "transaction": other }).to_string()),
        (200, json!({ "transaction": forged }).to_string()),
        (200, "not json".to_string()),
        (
            404,
            r#"{"error":{"code":"not_found","message":"not found"}}"#.to_string()
        ),
    ]);
    let transport = transport(&api);
    let hash = transaction.hash();
    assert!(matches!(
        transport.fetch(&hash),
        Err(Error::UnexpectedResponse { .. })
    ));
    assert!(matches!(transport.fetch(&hash), Err(Error::Invalid(_))));
    assert!(matches!(
        transport.fetch(&hash),
        Err(Error::UnexpectedResponse { .. })
    ));
    assert!(matches!(
        transport.fetch(&hash),
        Err(Error::UnknownTransaction(h)) if h == hash
    ));
}

fn v1_with_amount(motes: u64) -> Transaction {
    unsigned_transfer_v1(
        header(),
        InitiatorAddr::AccountHash(account_of(&key(1))),
        account_of(&key(2)),
        motes.into(),
        None
    )
    .unwrap()
}

#[test]
fn an_error_answer_is_reported_without_the_token() {
    // What CSPR.cloud answered on casper-test to a V1 sent to /awaiting-deploys.
    let answer = r#"{"error":{"code":"invalid_input","message":"awaiting transaction expired"}}"#;
    let api = Server::start(vec![(400, answer.to_string())]);
    let transport = transport(&api);
    let error = transport.publish(&v1()).unwrap_err();
    let Error::Http { status, body, .. } = &error else {
        panic!("{error:?}")
    };
    assert_eq!(*status, 400);
    assert_eq!(body, answer);
    assert!(!error.to_string().contains(TOKEN));
    assert!(!format!("{error:?}").contains(TOKEN));
    assert!(!format!("{transport:?}").contains(TOKEN));
}

#[test]
fn no_answer_is_a_network_error() {
    // Nothing listens on the discard port.
    let transport = CsprCloudTransport::new("http://127.0.0.1:9", "http://127.0.0.1:9", TOKEN);
    assert!(matches!(
        transport.publish(&v1()),
        Err(Error::Network { .. })
    ));
}

#[test]
fn waits_until_the_node_has_executed_the_transaction() {
    let transaction = v1();
    let node = Server::start(vec![
        // CSPR.cloud has not sent it yet.
        (
            200,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32003,"message":"No such transaction"}}"#
                .to_string()
        ),
        // Sent, not executed yet.
        (
            200,
            r#"{"jsonrpc":"2.0","id":1,"result":{"transaction":{},"execution_info":null}}"#
                .to_string()
        ),
        (
            200,
            r#"{"jsonrpc":"2.0","id":1,"result":{"transaction":{},"execution_info":{"block_hash":"00","block_height":1,"execution_result":{"Version2":{"initiator":{},"error_message":null,"limit":"100000000","consumed":"100000000","cost":"100000000","transfers":[],"size_estimate":1,"effects":[]}}}}}"#
                .to_string()
        ),
    ]);
    let transport = CsprCloudTransport::new("http://127.0.0.1:9", &node.url, TOKEN)
        .with_poll_interval(Duration::from_millis(10));
    let execution = transport
        .wait_for_execution(&transaction.hash(), Duration::from_secs(10))
        .unwrap();
    assert_eq!(
        execution,
        Execution {
            error_message: None,
            consumed: Some("100000000".to_string())
        }
    );
    assert!(execution.is_success());
    let requests = node.requests();
    assert_eq!(requests.len(), 3);
    // The token is for CSPR.cloud only.
    assert!(requests
        .iter()
        .all(|request| request.authorization.is_none()));
    assert_eq!(
        requests[0].json()["params"],
        json!({
            "transaction_hash": { "Version1": hex(&transaction) },
            "finalized_approvals": false
        })
    );
}

#[test]
fn reports_a_failed_execution_and_a_timeout() {
    let deploy = deploy();
    let node = Server::start(vec![
        (
            200,
            r#"{"jsonrpc":"2.0","id":1,"result":{"execution_info":{"execution_result":{"Version2":{"error_message":"Insufficient funds","consumed":"100000000"}}}}}"#
                .to_string()
        ),
        (
            200,
            r#"{"jsonrpc":"2.0","id":1,"result":{"execution_info":{"execution_result":{"Version1":{"Failure":{"error_message":"Out of gas","cost":"2500000000"}}}}}}"#
                .to_string()
        ),
        (200, r#"{"jsonrpc":"2.0","id":1,"result":{"execution_info":null}}"#.to_string()),
        (200, r#"{"jsonrpc":"2.0","id":1,"result":{"execution_info":null}}"#.to_string()),
    ]);
    let transport = CsprCloudTransport::new("http://127.0.0.1:9", &node.url, TOKEN)
        .with_poll_interval(Duration::from_millis(10));
    let hash = deploy.hash();
    let failed = transport.execution(&hash).unwrap().unwrap();
    assert_eq!(failed.error_message.as_deref(), Some("Insufficient funds"));
    assert!(!failed.is_success());
    let legacy = transport.execution(&hash).unwrap().unwrap();
    assert_eq!(legacy.error_message.as_deref(), Some("Out of gas"));
    assert_eq!(legacy.consumed.as_deref(), Some("2500000000"));
    assert!(matches!(
        transport.wait_for_execution(&hash, Duration::from_millis(5)),
        Err(Error::Timeout(h)) if h == hash
    ));
    assert_eq!(
        node.requests()[0].json()["params"]["transaction_hash"],
        json!({ "Deploy": hex(&deploy) })
    );
}

#[test]
fn only_the_casper_chains_have_an_api() {
    let testnet = CsprCloudTransport::for_chain("casper-test", TOKEN).unwrap();
    assert_eq!(testnet.api(), "https://api.testnet.cspr.cloud");
    let mainnet = CsprCloudTransport::for_chain("casper", TOKEN).unwrap();
    assert_eq!(mainnet.api(), "https://api.cspr.cloud");
    assert!(matches!(
        CsprCloudTransport::for_chain("casper-net-1", TOKEN),
        Err(Error::UnsupportedChain(_))
    ));
}

/// The CSPR.cloud access token: `CSPR_CLOUD_AUTH_TOKEN`, or the `CSPR_CLOUD_AUTH_TOKEN=` line of
/// the file in `CSPR_CLOUD_ENV_FILE` (default `~/.config/clodra/cspr-cloud.env`).
fn live_token() -> String {
    if let Ok(token) = std::env::var("CSPR_CLOUD_AUTH_TOKEN") {
        return token;
    }
    let path = std::env::var("CSPR_CLOUD_ENV_FILE").unwrap_or_else(|_| {
        format!(
            "{}/.config/clodra/cspr-cloud.env",
            std::env::var("HOME").unwrap_or_default()
        )
    });
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("set CSPR_CLOUD_AUTH_TOKEN or write it to {path}"));
    text.lines()
        .map(|line| line.trim().trim_start_matches("export "))
        .find_map(|line| line.strip_prefix("CSPR_CLOUD_AUTH_TOKEN="))
        .map(|token| token.trim_matches(|c| c == '"' || c == '\'').to_string())
        .unwrap_or_else(|| panic!("no CSPR_CLOUD_AUTH_TOKEN= line in {path}"))
}

/// Casper TESTNET only, and only by hand: a native transfer of 2.5 CSPR from KEY_1's account to
/// KEY_2's, through CSPR.cloud. KEY_1's account needs deployment >= 2 with KEY_1 and KEY_2
/// weighing 1 each (examples/multisig-testnet.sh tells how). The keys are read from the files
/// and never printed; so is the token.
///
/// ```text
/// KEY_1=owner.pem KEY_2=second.pem cargo test -p odra-casper-signing --test cspr_cloud \
///     -- --ignored live_testnet_multisig_transfer --nocapture
/// ```
#[test]
#[ignore = "Casper testnet with real keys and a CSPR.cloud token; run by hand"]
fn live_testnet_multisig_transfer() {
    let read_key = |name: &str| {
        let path = std::env::var(name).unwrap_or_else(|_| panic!("set {name} to a key file"));
        SecretKey::from_file(&path).unwrap_or_else(|_| panic!("cannot read the key in {name}"))
    };
    let (key_1, key_2) = (read_key("KEY_1"), read_key("KEY_2"));
    let transport = CsprCloudTransport::for_chain("casper-test", live_token()).unwrap();
    let unsigned = unsigned_transfer_v1(
        Header {
            chain_name: "casper-test".to_string(),
            timestamp: Timestamp::now(),
            ttl: TimeDiff::from_seconds(1800),
            payment: 100_000_000
        },
        InitiatorAddr::AccountHash(account_of(&key_1)),
        account_of(&key_2),
        2_500_000_000u64.into(),
        None
    )
    .unwrap();
    let hash = unsigned.hash();
    println!("transaction {hash}");

    // Machine 1 creates the awaiting transaction with its signature.
    transport
        .publish(&merge(unsigned.clone(), [sign(&unsigned, &key_1)]).unwrap())
        .unwrap();
    let fetched = transport.fetch(&hash).unwrap();
    println!("fetched with {} approval(s)", fetched.approvals().len());
    assert_eq!(fetched.approvals().len(), 1);

    // Machine 2 adds its own; CSPR.cloud sends the transaction at the threshold.
    transport
        .add_approval(&hash, sign(&fetched, &key_2))
        .unwrap();
    let execution = transport
        .wait_for_execution(&hash, Duration::from_secs(300))
        .unwrap();
    println!("{execution:?}");
    assert!(execution.is_success());
}
