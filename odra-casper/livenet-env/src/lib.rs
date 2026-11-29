//! This crate provides a host environment for the livenet.
mod error;
mod livenet_contract_env;
mod livenet_host;

use livenet_host::LivenetHost;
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The tests that read or set the livenet environment variables run one at a time.
    pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn env_safe_reports_a_missing_variable() {
        let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            std::env::var("ODRA_CASPER_LIVENET_NODE_ADDRESS").ok(),
            None,
            "the test process must not have the livenet variables set"
        );
        match env_safe() {
            Err(LivenetError::EnvVariableNotSet(name)) => {
                assert_eq!(name, "ODRA_CASPER_LIVENET_NODE_ADDRESS")
            }
            Err(other) => panic!("unexpected {other:?}"),
            Ok(_) => panic!("built a livenet env without its variables")
        }
    }
}
