//! Node state and configuration methods.

use crate::casper_client::rpc;
use crate::casper_client::Result;
use crate::error::LivenetError::{BlockTimeError, ClientError};
use crate::utils::block_on;
use crate::utils::retry_on_rate_limit;
use casper_client::rpcs::results::{
    GetChainspecResult, GetNodeStatusResult, GetStateRootHashResult
};
use casper_types::{BlockHash, Digest, TimeDiff};
use std::str::FromStr;
use toml::Value;

/// How long a read after a transaction waits for the node to have the transaction's block.
const BLOCK_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(600)
} else {
    std::time::Duration::from_secs(30)
};
/// How often the node is asked for that block meanwhile.
const BLOCK_POLL: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(100)
} else {
    std::time::Duration::from_secs(1)
};

/// The state root hash in a `chain_get_block` result (a V1 or V2 block).
fn block_state_root_hash(result: &serde_json::Value) -> Option<Digest> {
    let block = result.get("block_with_signatures")?.get("block")?;
    let header = block
        .get("Version2")
        .or_else(|| block.get("Version1"))?
        .get("header")?;
    Digest::from_hex(header.get("state_root_hash")?.as_str()?).ok()
}

/// Node-related methods implementation for CasperClient.
impl super::CasperClient {
    /// Returns the current block_time
    pub fn get_block_time(&self) -> Result<u64> {
        block_on(self.get_block_time_async())
    }

    /// Returns the current block_time
    pub async fn get_block_time_async(&self) -> Result<u64> {
        let block_time = self
            .rpc_call::<GetNodeStatusResult>(rpc::GET_NODE_STATUS, None)
            .await
            .map_err(|_| BlockTimeError)?
            .result
            .last_added_block_info
            .ok_or(BlockTimeError)?
            .timestamp
            .millis();
        Ok(block_time)
    }

    /// Query the node for the current state root hash.
    pub async fn get_state_root_hash(&self) -> Result<String> {
        let digest = self.get_state_root_hash_digest().await?;
        Ok(base16::encode_lower(&digest))
    }

    /// Returns the current state root hash, reusing a recently fetched one (see
    /// `STATE_ROOT_HASH_TTL`) so a burst of queries does not ask the node for it every time.
    ///
    /// After a transaction this client sent, the first read uses the state of the block it was
    /// executed in: the node may not have that block yet when the event stream reports it (the
    /// stream can come from another node), and its latest state root would then be older.
    pub async fn get_state_root_hash_digest(&self) -> Result<Digest> {
        if let Some(digest) = self.cached_state_root_hash() {
            return Ok(digest);
        }
        let executed_in = self.executed_in.borrow_mut().take();
        if let Some(block) = executed_in {
            if let Some(digest) = self.state_root_hash_of_block(block).await {
                self.cache_state_root_hash(digest);
                return Ok(digest);
            }
        }
        let digest = self.fetch_state_root_hash_digest().await?;
        self.cache_state_root_hash(digest);
        Ok(digest)
    }

    /// The state root hash of `block`, asked until the node has the block, at most
    /// [BLOCK_WAIT]; `None` (and a warning) when it does not get it.
    async fn state_root_hash_of_block(&self, block: BlockHash) -> Option<Digest> {
        let started = std::time::Instant::now();
        loop {
            match self
                .rpc_call::<serde_json::Value>(rpc::GET_BLOCK, rpc::params::get_block(block))
                .await
            {
                Ok(response) => {
                    if let Some(digest) = block_state_root_hash(&response.result) {
                        return Some(digest);
                    }
                }
                Err(e) => crate::log::debug(format!("[TX] chain_get_block {block}: {e}"))
            }
            if started.elapsed() >= BLOCK_WAIT {
                crate::log::warn(format!(
                    "The node {} does not have block {block} yet, where the last transaction was                      executed; reading its latest state, which may not show the transaction.",
                    self.configuration.node_address()
                ));
                return None;
            }
            tokio::time::sleep(BLOCK_POLL).await;
        }
    }

    async fn fetch_state_root_hash_digest(&self) -> Result<Digest> {
        let response = retry_on_rate_limit("chain_get_state_root_hash", || {
            self.rpc_call::<GetStateRootHashResult>(rpc::GET_STATE_ROOT_HASH, None)
        })
        .await
        .map_err(|e| {
            crate::error::LivenetError::ClientError(format!(
                "Couldn't get state root hash from node: {:?}, error: {}",
                self.configuration.node_address(),
                e
            ))
        })?;
        response.result.state_root_hash.ok_or_else(|| {
            crate::error::LivenetError::ClientError(format!(
                "State root hash not available from node: {:?}",
                self.configuration.node_address()
            ))
        })
    }

    /// Gets the chainspec from the node.
    pub(crate) async fn chainspec(&self) -> Value {
        self.chainspec_value()
            .await
            .unwrap_or_else(|e| panic!("{}", e.error_message()))
    }

    /// The node's chainspec, parsed; an error instead of a panic when it cannot be read.
    pub(crate) async fn chainspec_value(&self) -> Result<Value> {
        let chainspec = self
            .rpc_call::<GetChainspecResult>(rpc::GET_CHAINSPEC, None)
            .await
            .map_err(|e| {
                ClientError(format!(
                    "Couldn't get chainspec from node: {:?}, reason: {:?}",
                    self.configuration.node_address(),
                    e
                ))
            })?
            .result;
        let toml_bytes: &[u8] = chainspec.chainspec_bytes.chainspec_bytes();
        let toml = String::from_utf8(toml_bytes.to_vec())
            .map_err(|e| ClientError(format!("The chainspec is not UTF-8: {e}")))?;
        toml::from_str(&toml)
            .map_err(|e| ClientError(format!("Couldn't parse chainspec bytes: {e:?}")))
    }

    /// `transactions.max_ttl` of a chainspec.
    pub(crate) fn chainspec_max_ttl(chainspec: &Value) -> Result<TimeDiff> {
        let max_ttl = chainspec
            .get("transactions")
            .and_then(|transactions| transactions.get("max_ttl"))
            .and_then(Value::as_str)
            .ok_or_else(|| ClientError(String::from("No transactions.max_ttl in the chainspec")))?;
        TimeDiff::from_str(max_ttl).map_err(|e| {
            ClientError(format!(
                "Couldn't parse transactions.max_ttl {max_ttl:?}: {e}"
            ))
        })
    }

    /// Extracts era duration from chainspec.
    pub(crate) fn era_duration(chainspec: &Value) -> Result<u64> {
        let era_duration = chainspec
            .get("core")
            .unwrap_or_else(|| panic!("Couldn't get core from chainspec"))
            .get("era_duration")
            .unwrap_or_else(|| {
                panic!("Couldn't get era_duration from chainspec");
            });
        let era_duration_str = era_duration.as_str().ok_or_else(|| {
            crate::error::LivenetError::ClientError(format!(
                "era_duration is not a string in chainspec: {:?}",
                era_duration
            ))
        })?;
        let time_diff = TimeDiff::from_str(era_duration_str).map_err(|e| {
            crate::error::LivenetError::ClientError(format!(
                "Couldn't parse era_duration from chainspec: {:?}, error: {}",
                era_duration, e
            ))
        })?;
        Ok(time_diff.millis())
    }
}

#[cfg(test)]
mod tests {
    //! A mock node on a local port: `chain_get_block` knows the block only from its `known_after`th
    //! request on, `chain_get_state_root_hash` answers an older root.
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::CasperClient;
    use crate::utils::block_on;
    use casper_types::{BlockHash, Digest};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const BLOCK_ROOT: [u8; 32] = [0xb1; 32];
    const LATEST_ROOT: [u8; 32] = [0xa0; 32];

    /// Starts the node; returns its URL and the JSON-RPC methods it was asked, in order.
    fn node(known_after: Option<usize>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let methods = Arc::new(Mutex::new(Vec::<String>::new()));
        let log = methods.clone();
        std::thread::spawn(move || {
            for mut connection in listener.incoming().flatten() {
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
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let method = request["method"].as_str().unwrap().to_string();
                let asked = {
                    let mut log = log.lock().unwrap();
                    log.push(method.clone());
                    log.iter().filter(|m| **m == method).count()
                };
                let answer = match method.as_str() {
                    "chain_get_block" if known_after.is_some_and(|n| asked >= n) => {
                        assert_eq!(
                            request["params"]["block_identifier"]["Hash"],
                            "cc".repeat(32)
                        );
                        serde_json::json!({ "result": { "api_version": "2.0.0",
                            "block_with_signatures": { "proofs": [], "block": { "Version2": {
                                "hash": "cc".repeat(32),
                                "header": { "state_root_hash": hex(BLOCK_ROOT) } } } } } })
                    }
                    "chain_get_block" => serde_json::json!({
                        "error": { "code": -32001, "message": "block not known" }
                    }),
                    "chain_get_state_root_hash" => serde_json::json!({
                        "result": { "api_version": "2.0.0", "state_root_hash": hex(LATEST_ROOT) }
                    }),
                    other => panic!("unexpected {other}")
                };
                let mut answer = answer;
                answer["jsonrpc"] = "2.0".into();
                answer["id"] = request["id"].clone();
                let answer = answer.to_string();
                let _ = write!(
                    connection,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{}",
                    answer.len(),
                    answer
                );
            }
        });
        (url, methods)
    }

    fn hex(bytes: [u8; 32]) -> String {
        base16::encode_lower(&bytes)
    }

    fn client(url: &str) -> CasperClient {
        CasperClient::new(CasperClientConfiguration {
            node_address: url.to_string(),
            events_url: format!("{url}/events"),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: None,
            account: None,
            signing_transport: Default::default()
        })
    }

    fn block() -> Option<BlockHash> {
        Some(BlockHash::new(Digest::from([0xcc; 32])))
    }

    #[test]
    fn the_read_after_a_transaction_waits_for_its_block() {
        // The node learns the block at the third request; its latest root is older.
        let (url, methods) = node(Some(3));
        let client = client(&url);
        client.transaction_executed_in(block());

        let root = block_on(client.get_state_root_hash_digest()).unwrap();

        assert_eq!(root, Digest::from(BLOCK_ROOT));
        assert_eq!(*methods.lock().unwrap(), ["chain_get_block"; 3]);
        // Cached: the next read asks nothing.
        assert_eq!(block_on(client.get_state_root_hash_digest()).unwrap(), root);
        assert_eq!(methods.lock().unwrap().len(), 3);
    }

    #[test]
    fn a_block_the_node_never_gets_falls_back_to_its_latest_state() {
        let (url, methods) = node(None);
        let client = client(&url);
        client.transaction_executed_in(block());

        let root = block_on(client.get_state_root_hash_digest()).unwrap();

        assert_eq!(root, Digest::from(LATEST_ROOT));
        let methods = methods.lock().unwrap();
        assert_eq!(methods.last().unwrap(), "chain_get_state_root_hash");
        assert!(methods.iter().filter(|m| *m == "chain_get_block").count() > 1);
    }

    #[test]
    fn without_a_block_the_latest_state_is_read() {
        let (url, methods) = node(Some(1));
        let client = client(&url);
        client.transaction_executed_in(None);

        let root = block_on(client.get_state_root_hash_digest()).unwrap();

        assert_eq!(root, Digest::from(LATEST_ROOT));
        assert_eq!(*methods.lock().unwrap(), ["chain_get_state_root_hash"]);
    }
}
