//! Node state and configuration methods.

use crate::casper_client::Result;
use crate::error::LivenetError::BlockTimeError;
use crate::utils::block_on;
use crate::utils::retry_on_rate_limit;
use casper_client::cli::{get_node_status, get_state_root_hash};
use casper_client::get_chainspec;
use casper_types::{Digest, TimeDiff};
use std::str::FromStr;
use toml::Value;

/// Node-related methods implementation for CasperClient.
impl super::CasperClient {
    /// Returns the current block_time
    pub fn get_block_time(&self) -> Result<u64> {
        block_on(self.get_block_time_async())
    }

    /// Returns the current block_time
    pub async fn get_block_time_async(&self) -> Result<u64> {
        let block_time = get_node_status(
            &self.rpc_id(),
            self.configuration.node_address(),
            self.configuration.verbosity()
        )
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
    pub async fn get_state_root_hash_digest(&self) -> Result<Digest> {
        if let Some(digest) = self.cached_state_root_hash() {
            return Ok(digest);
        }
        let digest = self.fetch_state_root_hash_digest().await?;
        self.cache_state_root_hash(digest);
        Ok(digest)
    }

    async fn fetch_state_root_hash_digest(&self) -> Result<Digest> {
        let rpc_id = self.rpc_id();
        let response = retry_on_rate_limit("chain_get_state_root_hash", || {
            get_state_root_hash(
                &rpc_id,
                self.configuration.node_address(),
                self.configuration.verbosity(),
                ""
            )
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
        let chainspec = get_chainspec(
            self.rpc_id_typed(),
            self.configuration.node_address(),
            self.configuration.verbosity_typed()
        )
        .await
        .unwrap_or_else(|e| {
            panic!(
                "Couldn't get chainspec from node: {:?}, reason: {:?}",
                self.configuration.node_address(),
                e
            )
        })
        .result;
        let toml_bytes: &[u8] = chainspec.chainspec_bytes.chainspec_bytes();
        let toml = String::from_utf8(toml_bytes.to_vec()).unwrap();
        toml::from_str(&toml).unwrap_or_else(|e| panic!("Couldn't parse chainspec bytes: {:?}", e))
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
    use crate::casper_client::CasperClient;
    use crate::error::LivenetError;

    fn chainspec(core: &str) -> toml::Value {
        toml::from_str(&format!("[core]\n{core}\n")).unwrap()
    }

    #[test]
    fn pinned_state_root_hash_is_served_without_the_node() {
        use crate::casper_client::configuration::CasperClientConfiguration;
        let pinned = casper_types::Digest::hash(b"pinned");
        let client = CasperClient::new(CasperClientConfiguration {
            node_address: "http://127.0.0.1:1".to_string(),
            events_url: "http://127.0.0.1:1/events".to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: Some(pinned)
        });
        let hex = crate::utils::block_on(client.get_state_root_hash()).unwrap();
        assert_eq!(hex, base16::encode_lower(&pinned));
        assert_eq!(hex, hex.to_lowercase());
    }

    #[test]
    fn era_duration_is_read_in_milliseconds() {
        let chainspec = chainspec("era_duration = '2 hours'");
        assert_eq!(CasperClient::era_duration(&chainspec).unwrap(), 7_200_000);
    }

    #[test]
    fn era_duration_must_be_a_duration_string() {
        match CasperClient::era_duration(&chainspec("era_duration = 7200")) {
            Err(LivenetError::ClientError(message)) => {
                assert!(
                    message.starts_with("era_duration is not a string"),
                    "{message}"
                )
            }
            other => panic!("unexpected {other:?}")
        }
        match CasperClient::era_duration(&chainspec("era_duration = 'two hours'")) {
            Err(LivenetError::ClientError(message)) => {
                assert!(
                    message.starts_with("Couldn't parse era_duration"),
                    "{message}"
                )
            }
            other => panic!("unexpected {other:?}")
        }
    }
}
