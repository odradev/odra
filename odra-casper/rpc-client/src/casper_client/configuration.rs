use crate::casper_client::{
    ENV_ACCOUNT_PREFIX, ENV_CHAIN_NAME, ENV_CSPR_CLOUD_AUTH_TOKEN, ENV_EVENTS_ADDRESS,
    ENV_GAS_PRICE_TOLERANCE, ENV_LIVENET_ENV_FILE, ENV_NODE_ADDRESS, ENV_SECRET_KEY,
    ENV_STATE_ROOT_HASH, ENV_TTL
};
use crate::error::LivenetError;
use crate::log;
use crate::utils::{get_env_variable, get_optional_env_variable};
use casper_client::Verbosity;
use casper_types::Digest;
use casper_types::TimeDiff;
use odra_core::casper_types::SecretKey;
use std::path::PathBuf;

const DEFAULT_TTL: u32 = 5 * 60; // Seconds.
const DEFAULT_GAS_TOLERANCE: u8 = 1;

#[derive(Debug)]
pub struct CasperClientConfiguration {
    pub node_address: String,
    pub events_url: String,
    pub chain_name: String,
    pub secret_keys: Vec<SecretKey>,
    pub secret_key_paths: Vec<String>,
    pub cspr_cloud_auth_token: Option<String>,
    pub gas_price_tolerance: u8,
    pub ttl: u32,
    /// Pins every read to this state root hash and disables transactions.
    pub state_root_hash: Option<Digest>
}

impl CasperClientConfiguration {
    pub fn from_env() -> Result<Self, LivenetError> {
        // Check for additional .env file
        let additional_env_file = std::env::var(ENV_LIVENET_ENV_FILE);

        if let Ok(additional_env_file) = additional_env_file {
            let filename = PathBuf::from(additional_env_file).with_extension("env");
            dotenvy::from_filename(filename).ok();
        }

        // Load .env
        dotenvy::dotenv().ok();

        // Initialize logging from environment variable
        log::init_log_level();

        let node_address = get_env_variable(ENV_NODE_ADDRESS)?;
        let chain_name = get_env_variable(ENV_CHAIN_NAME)?;
        let events_url = get_env_variable(ENV_EVENTS_ADDRESS)?;
        let ttl = get_optional_env_variable(ENV_TTL)
            .and_then(|ttl| ttl.parse::<u32>().ok())
            .unwrap_or(DEFAULT_TTL);
        let gas_price_tolerance = get_optional_env_variable(ENV_GAS_PRICE_TOLERANCE)
            .and_then(|ttl| ttl.parse::<u8>().ok())
            .unwrap_or(DEFAULT_GAS_TOLERANCE);

        let state_root_hash = match get_optional_env_variable(ENV_STATE_ROOT_HASH) {
            None => None,
            Some(hex) => Some(Digest::from_hex(hex.trim()).map_err(|e| {
                LivenetError::ClientError(format!(
                    "{ENV_STATE_ROOT_HASH} is not a valid state root hash: {e}"
                ))
            })?)
        };

        let (secret_keys, secret_key_paths) = Self::secret_keys_from_env()?;
        Ok(CasperClientConfiguration {
            node_address,
            chain_name,
            secret_keys,
            secret_key_paths,
            cspr_cloud_auth_token: get_optional_env_variable(ENV_CSPR_CLOUD_AUTH_TOKEN),
            events_url,
            gas_price_tolerance,
            ttl,
            state_root_hash
        })
    }

    /// Loads secret keys from ENV_SECRET_KEY file and ENV_ACCOUNT_PREFIX files.
    /// e.g. ENV_SECRET_KEY=secret_key.pem, ENV_ACCOUNT_PREFIX=account_1_key.pem
    /// This will load secret_key.pem as account 0 and account_1_key.pem as account 1.
    fn secret_keys_from_env() -> Result<(Vec<SecretKey>, Vec<String>), LivenetError> {
        let mut secret_keys = vec![];
        let mut secret_key_paths = vec![];
        let file_name = get_env_variable(ENV_SECRET_KEY)?;
        secret_keys.push(
            SecretKey::from_file(file_name.clone()).map_err(LivenetError::SecrectKeyLoadError)?
        );
        secret_key_paths.push(file_name);

        let mut i = 1;
        while let Ok(key_filename) = std::env::var(format!("{}{}", ENV_ACCOUNT_PREFIX, i)) {
            secret_keys.push(
                SecretKey::from_file(&key_filename).map_err(LivenetError::SecrectKeyLoadError)?
            );
            secret_key_paths.push(key_filename);
            i += 1;
        }
        Ok((secret_keys, secret_key_paths))
    }

    pub fn verbosity(&self) -> u64 {
        Verbosity::Low as u64
    }

    pub fn verbosity_typed(&self) -> Verbosity {
        Verbosity::Low
    }

    pub fn ttl(&self) -> TimeDiff {
        TimeDiff::from_seconds(self.ttl)
    }

    pub fn chain_name(&self) -> &str {
        &self.chain_name
    }

    /// Node rpc address.
    pub fn node_address_rpc(&self) -> String {
        format!("{}/rpc", self.node_address())
    }

    /// Node address.
    pub fn node_address(&self) -> &str {
        &self.node_address
    }

    /// Gas price tolerance
    pub fn gas_price_tolerance(&self) -> u8 {
        self.gas_price_tolerance
    }

    pub fn transaction_url(&self, transaction_id: &str) -> Option<String> {
        match self.chain_name.as_str() {
            "casper-test" => Some(format!(
                "https://testnet.cspr.live/transaction/{}",
                transaction_id
            )),
            "casper" => Some(format!("https://cspr.live/transaction/{}", transaction_id)),
            _ => None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use odra_core::casper_types::PublicKey;
    use std::sync::Mutex;

    /// `from_env` reads the process environment: one test at a time.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    const STATE_ROOT_HASH: &str =
        "0303030303030303030303030303030303030303030303030303030303030303";

    /// Every variable `from_env` reads, removed before and after each test.
    const VARIABLES: [&str; 12] = [
        ENV_SECRET_KEY,
        ENV_NODE_ADDRESS,
        ENV_EVENTS_ADDRESS,
        ENV_CHAIN_NAME,
        ENV_CSPR_CLOUD_AUTH_TOKEN,
        ENV_LIVENET_ENV_FILE,
        ENV_TTL,
        ENV_GAS_PRICE_TOLERANCE,
        ENV_STATE_ROOT_HASH,
        "ODRA_CASPER_LIVENET_KEY_1",
        "ODRA_CASPER_LIVENET_KEY_2",
        "ODRA_CASPER_LIVENET_KEY_3"
    ];

    /// A scratch directory with test keys (generated from fixed seeds) and the environment
    /// cleared of the livenet variables; both are cleaned up when dropped.
    struct TestEnv {
        dir: PathBuf,
        _lock: std::sync::MutexGuard<'static, ()>
    }

    impl TestEnv {
        fn new(name: &str) -> Self {
            let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            clear_variables();
            let dir = std::env::temp_dir().join(format!(
                "odra-rpc-client-config-{}-{name}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self { dir, _lock: lock }
        }

        /// Writes the test key of `seed` and returns its path.
        fn key(&self, seed: u8) -> String {
            let path = self.dir.join(format!("key_{seed}.pem"));
            test_key(seed).to_file(&path).unwrap();
            path.to_string_lossy().into_owned()
        }

        fn set(&self, name: &str, value: &str) {
            std::env::set_var(name, value);
        }

        /// The required variables, with one account.
        fn set_required(&self) {
            self.set(ENV_NODE_ADDRESS, "http://node:7777");
            self.set(ENV_CHAIN_NAME, "casper-test");
            self.set(ENV_EVENTS_ADDRESS, "http://node:9999/events");
            self.set(ENV_SECRET_KEY, &self.key(1));
        }
    }

    impl Drop for TestEnv {
        fn drop(&mut self) {
            clear_variables();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn clear_variables() {
        for name in VARIABLES {
            std::env::remove_var(name);
        }
    }

    fn test_key(seed: u8) -> SecretKey {
        SecretKey::ed25519_from_bytes([seed; 32]).unwrap()
    }

    fn public_keys(configuration: &CasperClientConfiguration) -> Vec<PublicKey> {
        configuration
            .secret_keys
            .iter()
            .map(PublicKey::from)
            .collect()
    }

    #[test]
    fn every_variable_is_read() {
        let env = TestEnv::new("every");
        env.set_required();
        let key_1 = env.key(2);
        let key_2 = env.key(3);
        env.set("ODRA_CASPER_LIVENET_KEY_1", &key_1);
        env.set("ODRA_CASPER_LIVENET_KEY_2", &key_2);
        env.set(ENV_TTL, "120");
        env.set(ENV_GAS_PRICE_TOLERANCE, "3");
        env.set(ENV_CSPR_CLOUD_AUTH_TOKEN, "token");
        env.set(ENV_STATE_ROOT_HASH, &format!(" {STATE_ROOT_HASH}\n"));

        let configuration = CasperClientConfiguration::from_env().unwrap();
        assert_eq!(configuration.node_address, "http://node:7777");
        assert_eq!(configuration.chain_name, "casper-test");
        assert_eq!(configuration.events_url, "http://node:9999/events");
        assert_eq!(configuration.ttl, 120);
        assert_eq!(configuration.gas_price_tolerance, 3);
        assert_eq!(
            configuration.cspr_cloud_auth_token.as_deref(),
            Some("token")
        );
        assert_eq!(
            configuration.state_root_hash,
            Some(Digest::from_hex(STATE_ROOT_HASH).unwrap())
        );
        assert_eq!(
            public_keys(&configuration),
            [1, 2, 3]
                .map(|seed| PublicKey::from(&test_key(seed)))
                .to_vec()
        );
        assert_eq!(
            configuration.secret_key_paths,
            vec![env.key(1), key_1, key_2]
        );
    }

    #[test]
    fn optional_variables_have_defaults() {
        let env = TestEnv::new("defaults");
        env.set_required();
        let configuration = CasperClientConfiguration::from_env().unwrap();
        assert_eq!(configuration.ttl, 300);
        assert_eq!(configuration.gas_price_tolerance, 1);
        assert_eq!(configuration.cspr_cloud_auth_token, None);
        assert_eq!(configuration.state_root_hash, None);
        assert_eq!(
            public_keys(&configuration),
            vec![PublicKey::from(&test_key(1))]
        );
        assert_eq!(configuration.secret_key_paths, vec![env.key(1)]);
    }

    /// Records the current behaviour: a value that does not parse is dropped silently, with no
    /// error or warning. Reported, not a requirement.
    #[test]
    fn unparsable_numbers_fall_back_to_the_defaults() {
        let env = TestEnv::new("unparsable");
        env.set_required();
        env.set(ENV_TTL, "five minutes");
        env.set(ENV_GAS_PRICE_TOLERANCE, "256");
        let configuration = CasperClientConfiguration::from_env().unwrap();
        assert_eq!(configuration.ttl, 300);
        assert_eq!(configuration.gas_price_tolerance, 1);
    }

    #[test]
    fn additional_accounts_stop_at_the_first_gap() {
        let env = TestEnv::new("gap");
        env.set_required();
        let key_2 = env.key(3);
        env.set("ODRA_CASPER_LIVENET_KEY_2", &key_2);
        let configuration = CasperClientConfiguration::from_env().unwrap();
        assert_eq!(configuration.secret_keys.len(), 1);
    }

    #[test]
    fn unreadable_key_file_is_an_error() {
        let env = TestEnv::new("unreadable");
        env.set_required();
        let missing = env.dir.join("missing.pem");
        env.set("ODRA_CASPER_LIVENET_KEY_1", &missing.to_string_lossy());
        assert!(matches!(
            CasperClientConfiguration::from_env(),
            Err(LivenetError::SecrectKeyLoadError(_))
        ));
        std::env::remove_var("ODRA_CASPER_LIVENET_KEY_1");
        env.set(ENV_SECRET_KEY, &missing.to_string_lossy());
        assert!(matches!(
            CasperClientConfiguration::from_env(),
            Err(LivenetError::SecrectKeyLoadError(_))
        ));
    }

    fn missing_variable(unset: &str) -> String {
        let env = TestEnv::new(&format!("missing-{unset}"));
        env.set_required();
        std::env::remove_var(unset);
        match CasperClientConfiguration::from_env() {
            Err(LivenetError::EnvVariableNotSet(name)) => name,
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn required_variables_must_be_set() {
        assert_eq!(missing_variable(ENV_NODE_ADDRESS), ENV_NODE_ADDRESS);
        assert_eq!(missing_variable(ENV_CHAIN_NAME), ENV_CHAIN_NAME);
        assert_eq!(missing_variable(ENV_EVENTS_ADDRESS), ENV_EVENTS_ADDRESS);
        assert_eq!(missing_variable(ENV_SECRET_KEY), ENV_SECRET_KEY);
    }

    #[test]
    fn invalid_state_root_hash_is_an_error() {
        let env = TestEnv::new("invalid-srh");
        env.set_required();
        env.set(ENV_STATE_ROOT_HASH, "not-a-hash");
        match CasperClientConfiguration::from_env() {
            Err(LivenetError::ClientError(message)) => assert!(
                message
                    .contains("ODRA_CASPER_LIVENET_STATE_ROOT_HASH is not a valid state root hash"),
                "{message}"
            ),
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn additional_env_file_is_named_without_its_extension() {
        let env = TestEnv::new("env-file");
        env.set_required();
        std::env::remove_var(ENV_CHAIN_NAME);
        std::fs::write(
            env.dir.join("testnet.env"),
            format!("{ENV_CHAIN_NAME}=from-the-env-file\n")
        )
        .unwrap();
        env.set(
            ENV_LIVENET_ENV_FILE,
            &env.dir.join("testnet").to_string_lossy()
        );
        let configuration = CasperClientConfiguration::from_env().unwrap();
        assert_eq!(configuration.chain_name, "from-the-env-file");
    }

    fn configuration(chain_name: &str) -> CasperClientConfiguration {
        CasperClientConfiguration {
            node_address: "http://node:7777".to_string(),
            events_url: "http://node:9999/events".to_string(),
            chain_name: chain_name.to_string(),
            secret_keys: vec![],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 2,
            ttl: 90,
            state_root_hash: None
        }
    }

    #[test]
    fn accessors() {
        let configuration = configuration("casper-net-1");
        assert_eq!(configuration.node_address(), "http://node:7777");
        assert_eq!(configuration.node_address_rpc(), "http://node:7777/rpc");
        assert_eq!(configuration.chain_name(), "casper-net-1");
        assert_eq!(configuration.gas_price_tolerance(), 2);
        assert_eq!(configuration.ttl(), TimeDiff::from_seconds(90));
    }

    #[test]
    fn transaction_links_exist_for_the_public_networks_only() {
        assert_eq!(
            configuration("casper-test").transaction_url("ab01"),
            Some("https://testnet.cspr.live/transaction/ab01".to_string())
        );
        assert_eq!(
            configuration("casper").transaction_url("ab01"),
            Some("https://cspr.live/transaction/ab01".to_string())
        );
        assert_eq!(configuration("casper-net-1").transaction_url("ab01"), None);
    }
}
