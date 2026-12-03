//! Node state and configuration methods.

use crate::casper_client::rpc;
use crate::casper_client::Result;
use crate::error::LivenetError::{BlockTimeError, ClientError};
use crate::utils::block_on;
use crate::utils::retry_on_rate_limit;
use casper_client::rpcs::results::{
    GetChainspecResult, GetNodeStatusResult, GetStateRootHashResult
};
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
    pub async fn get_state_root_hash_digest(&self) -> Result<Digest> {
        if let Some(digest) = self.cached_state_root_hash() {
            return Ok(digest);
        }
        let digest = self.fetch_state_root_hash_digest().await?;
        self.cache_state_root_hash(digest);
        Ok(digest)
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
