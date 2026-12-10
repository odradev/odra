//! This crate provides a host environment for the livenet.
mod error;
mod livenet_contract_env;
mod livenet_host;

use livenet_host::LivenetHost;
use odra_casper_rpc_client::casper_client::configuration::CasperClientConfiguration;
pub use odra_casper_rpc_client::casper_client::multisig::{
    cspr_cloud_serves, limit_signing_rounds, SigningPlan, SigningRoundsGuard,
    SigningTransportConfig
};
use odra_casper_rpc_client::casper_client::CasperClient;
pub use odra_casper_rpc_client::casper_client::{ENV_ACCOUNT, ENV_SIGNING_TRANSPORT};
pub use odra_casper_rpc_client::error::LivenetError;
use odra_core::host::HostEnv;

/// Returns a host environment for the livenet.
pub fn env() -> HostEnv {
    let env = LivenetHost::new();
    HostEnv::new(env)
}

/// Returns a non-failing host env for the livent
pub fn env_safe() -> Result<HostEnv, LivenetError> {
    let env = LivenetHost::new_safe()?;
    Ok(HostEnv::new(env))
}

/// Loads the `.env` files the livenet configuration is read from into the process environment,
/// keeping the variables already set; see [CasperClientConfiguration::load_env_files].
pub fn load_env_files() {
    CasperClientConfiguration::load_env_files();
}

/// Which of the loaded keys sign for the account set by `ODRA_CASPER_LIVENET_ACCOUNT`, and whether
/// they reach its `deployment` threshold, read from the node; `None` without that variable (the
/// active key sends on its own).
pub fn signing_plan() -> Result<Option<SigningPlan>, LivenetError> {
    let configuration = CasperClientConfiguration::from_env()?;
    if configuration.account.is_none() {
        return Ok(None);
    }
    CasperClient::new(configuration).signing_plan()
}
