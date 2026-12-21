//! Transactions that run as an account other than the signing key (`ODRA_CASPER_LIVENET_ACCOUNT`).
//!
//! The account's associated keys sign, and the transaction counts their weights against the
//! account's `deployment` threshold. When the keys loaded here weigh enough, the transaction is
//! sent as usual; when they do not, it goes to the [SigningTransport] set on the client (e.g.
//! CSPR.cloud, which sends it once the other signers add their approvals) and the client waits
//! for it until it expires.
//!
//! The transport comes from [SigningTransportConfig] (`ODRA_CASPER_LIVENET_SIGNING_TRANSPORT`) or
//! from [CasperClient::set_signing_transport](super::CasperClient::set_signing_transport). How many
//! transactions a process may hand to it can be limited with [limit_signing_rounds]: one round of
//! signatures per command in odra-cli.

use crate::casper_client::rpc;
use crate::casper_client::Result;
use crate::error::LivenetError;
use crate::log;
use crate::utils::{block_on, retry_on_rate_limit};
use casper_client::rpcs::results::GetAccountResult;
use casper_client::rpcs::AccountIdentifier;
use casper_types::account::{Account, AccountHash};
use casper_types::{InitiatorAddr, PublicKey, SecretKey, TimeDiff, Transaction};
use odra_casper_signing::{FileTransport, SigningTransport};
use std::path::PathBuf;
use std::sync::Mutex;

/// The longest TTL a node accepts when its chainspec cannot be read: `transactions.max_ttl` of the
/// Casper 2.x chainspec. A transaction handed to a [SigningTransport] gets the node's `max_ttl`,
/// so the other signers have as much time as possible.
pub const DEFAULT_MAX_TTL: TimeDiff = TimeDiff::from_seconds(2 * 60 * 60);

/// Where a transaction waits for the other signatures when the loaded keys do not reach the
/// account's `deployment` threshold (`ODRA_CASPER_LIVENET_SIGNING_TRANSPORT`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SigningTransportConfig {
    /// Nowhere: such a transaction is refused before it is sent (unset or `none`).
    #[default]
    None,
    /// An awaiting transaction on CSPR.cloud, which sends it once the signatures reach
    /// `deployment` (`cspr-cloud`). Needs `CSPR_CLOUD_AUTH_TOKEN` and the chain `casper-test` or
    /// `casper`.
    CsprCloud,
    /// A transaction file `<dir>/<hash>.json` for the other signers (`offline:<dir>`); the
    /// directory is created if missing.
    Offline(PathBuf)
}

/// Whether CSPR.cloud serves the chain `chain_name`: only `casper-test` and `casper` (mainnet).
pub fn cspr_cloud_serves(chain_name: &str) -> bool {
    matches!(chain_name.trim(), "casper-test" | "casper")
}

impl SigningTransportConfig {
    /// The transport a CLI uses when none is configured: CSPR.cloud on the chains it serves (and
    /// when the chain is not known yet), none elsewhere, e.g. on NCTL, where CSPR.cloud can never
    /// work and a transaction file (`offline:<dir>`) is the way.
    pub fn default_for_chain(chain_name: Option<&str>) -> Self {
        match chain_name.map(str::trim).filter(|chain| !chain.is_empty()) {
            Some(chain) if !cspr_cloud_serves(chain) => SigningTransportConfig::None,
            _ => SigningTransportConfig::CsprCloud
        }
    }

    /// Reads the value of `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT`: `none`, `cspr-cloud` or
    /// `offline:<dir>`.
    pub fn parse(value: &str) -> Result<Self> {
        let value = value.trim();
        match value {
            "" | "none" => Ok(SigningTransportConfig::None),
            "cspr-cloud" => Ok(SigningTransportConfig::CsprCloud),
            _ => match value.strip_prefix("offline:") {
                Some(dir) if !dir.trim().is_empty() => {
                    Ok(SigningTransportConfig::Offline(PathBuf::from(dir.trim())))
                }
                _ => Err(LivenetError::ClientError(format!(
                    "{} must be none, cspr-cloud or offline:<dir>, not {value:?}",
                    super::ENV_SIGNING_TRANSPORT
                )))
            }
        }
    }

    /// The value of `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT` that selects this transport.
    pub fn to_env_value(&self) -> String {
        match self {
            SigningTransportConfig::None => "none".to_string(),
            SigningTransportConfig::CsprCloud => "cspr-cloud".to_string(),
            SigningTransportConfig::Offline(dir) => format!("offline:{}", dir.display())
        }
    }

    /// The transport, built for the chain `chain_name` with the CSPR.cloud token `token`; `None`
    /// for [SigningTransportConfig::None]. The error says why it cannot be built.
    pub fn transport(
        &self,
        chain_name: &str,
        token: Option<&str>
    ) -> core::result::Result<Option<Box<dyn SigningTransport>>, String> {
        match self {
            SigningTransportConfig::None => Ok(None),
            SigningTransportConfig::Offline(dir) => {
                std::fs::create_dir_all(dir).map_err(|e| {
                    format!(
                        "Couldn't create the directory {} for the transaction files: {e}",
                        dir.display()
                    )
                })?;
                Ok(Some(Box::new(FileTransport::new(dir.clone()))))
            }
            SigningTransportConfig::CsprCloud => cspr_cloud_transport(chain_name, token)
        }
    }

    /// What the other signers do with the transaction `hash` once it is published here.
    pub fn instructions(&self, hash: &str) -> Option<String> {
        match self {
            SigningTransportConfig::None => None,
            SigningTransportConfig::CsprCloud => Some(format!(
                "It waits on CSPR.cloud as an awaiting transaction. The other signers add their \
                 signatures with `cargo odra tx sign {hash}`; CSPR.cloud sends it once they reach \
                 the deployment threshold."
            )),
            SigningTransportConfig::Offline(dir) => {
                let file = dir.join(format!("{hash}.json"));
                Some(format!(
                    "It is written to {file}. Pass the file to the other signers: each runs \
                     `cargo odra tx sign {file}`; then `cargo odra tx merge` collects the \
                     signatures and `cargo odra tx send` sends it.",
                    file = file.display()
                ))
            }
        }
    }
}

#[cfg(feature = "cspr-cloud")]
fn cspr_cloud_transport(
    chain_name: &str,
    token: Option<&str>
) -> core::result::Result<Option<Box<dyn SigningTransport>>, String> {
    let token = token.ok_or_else(|| {
        format!(
            "CSPR.cloud needs an access token in {}. Without one, write the transaction to a \
             file: {}=offline:<dir> (odra-cli --offline <dir>).",
            super::ENV_CSPR_CLOUD_AUTH_TOKEN,
            super::ENV_SIGNING_TRANSPORT
        )
    })?;
    let transport = odra_casper_signing::cspr_cloud::CsprCloudTransport::for_chain(
        chain_name, token
    )
    .map_err(|_| {
        format!(
            "CSPR.cloud keeps awaiting transactions only for the chains casper-test and \
                 casper, not {chain_name}. Write the transaction to a file instead: \
                 {}=offline:<dir> (odra-cli --offline <dir>).",
            super::ENV_SIGNING_TRANSPORT
        )
    })?;
    Ok(Some(Box::new(transport)))
}

#[cfg(not(feature = "cspr-cloud"))]
fn cspr_cloud_transport(
    _chain_name: &str,
    _token: Option<&str>
) -> core::result::Result<Option<Box<dyn SigningTransport>>, String> {
    Err(format!(
        "odra-casper-rpc-client was built without its cspr-cloud feature, so it cannot use \
         CSPR.cloud. Enable the feature, or write the transaction to a file: \
         {}=offline:<dir>.",
        super::ENV_SIGNING_TRANSPORT
    ))
}

/// How many more transactions this process may hand to a signing transport, and why it is
/// limited. `None`: no limit.
static SIGNING_ROUNDS: Mutex<Option<RoundLimit>> = Mutex::new(None);

#[derive(Debug, Clone)]
struct RoundLimit {
    left: usize,
    reason: String
}

/// Limits the transactions the whole process (every client, every thread) may hand to a signing
/// transport, until the returned guard is dropped; the limit before it comes back then.
/// Transactions sent directly do not count. `reason` goes into the error of a transaction that
/// is refused, before it is sent, for going over the limit.
///
/// odra-cli allows one round of signatures per command: a scenario cannot know in advance how
/// many transactions it sends, so a second one stops it instead of asking the other signers again.
#[must_use = "the limit is lifted when the guard is dropped"]
pub fn limit_signing_rounds(rounds: usize, reason: impl Into<String>) -> SigningRoundsGuard {
    let mut limit = SIGNING_ROUNDS.lock().unwrap_or_else(|e| e.into_inner());
    let previous = limit.replace(RoundLimit {
        left: rounds,
        reason: reason.into()
    });
    SigningRoundsGuard { previous }
}

/// Lifts the limit set by [limit_signing_rounds] when dropped, restoring the one before it.
#[derive(Debug)]
pub struct SigningRoundsGuard {
    previous: Option<RoundLimit>
}

impl Drop for SigningRoundsGuard {
    fn drop(&mut self) {
        *SIGNING_ROUNDS.lock().unwrap_or_else(|e| e.into_inner()) = self.previous.take();
    }
}

/// Serializes the tests that hand transactions to a transport, since the limit is process-wide.
#[cfg(test)]
pub(crate) static ROUNDS_TEST_LOCK: Mutex<()> = Mutex::new(());

/// Takes one round from the limit, or refuses the transaction when none is left.
pub(crate) fn take_signing_round(plan: &SigningPlan) -> Result<()> {
    let mut limit = SIGNING_ROUNDS.lock().unwrap_or_else(|e| e.into_inner());
    match limit.as_mut() {
        None => Ok(()),
        Some(limit) if limit.left > 0 => {
            limit.left -= 1;
            Ok(())
        }
        Some(limit) => Err(LivenetError::ExecutionError(format!(
            "Refused before sending: {}. This transaction would need another round of \
             signatures from the other keys of account {} (the loaded keys weigh {} of the {} it \
             needs).",
            limit.reason,
            plan.account.to_formatted_string(),
            plan.weight,
            plan.deployment
        )))
    }
}

/// Which of the loaded keys sign for the account, and whether their weight is enough.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SigningPlan {
    /// The account the transactions run as.
    pub account: AccountHash,
    /// The loaded keys that are associated keys of the account; they all sign.
    pub signers: Vec<PublicKey>,
    /// Their weight together.
    pub weight: u32,
    /// The account's `deployment` threshold.
    pub deployment: u8,
    /// The account's `key_management` threshold.
    pub key_management: u8,
    /// The account hashes of the loaded keys that are not associated keys of the account; they
    /// do not sign.
    pub skipped: Vec<AccountHash>
}

impl SigningPlan {
    /// One warning per loaded key that does not sign, naming its account hash.
    pub fn skipped_key_warnings(&self) -> Vec<String> {
        self.skipped
            .iter()
            .map(|key| {
                format!(
                    "The loaded key {} is not an associated key of account {}: it does not sign \
                     (its signature would make the node reject the transaction).",
                    key.to_formatted_string(),
                    self.account.to_formatted_string()
                )
            })
            .collect()
    }

    /// The loaded keys alone can send a transaction from the account.
    pub fn reaches_deployment(&self) -> bool {
        self.weight >= u32::from(self.deployment)
    }

    /// How much weight the other signers must add.
    pub fn missing_weight(&self) -> u32 {
        u32::from(self.deployment).saturating_sub(self.weight)
    }
}

/// The plan for `account` with the loaded `keys`: every key that is an associated key of the
/// account signs (a signature by any other key would make the node reject the transaction).
pub fn signing_plan(account: &Account, keys: &[SecretKey]) -> SigningPlan {
    let mut signers = Vec::new();
    let mut skipped = Vec::new();
    let mut weight = 0u32;
    for key in keys {
        let public_key = PublicKey::from(key);
        let account_hash = public_key.to_account_hash();
        if signers.contains(&public_key) || skipped.contains(&account_hash) {
            continue;
        }
        match account.associated_keys().get(&account_hash) {
            Some(key_weight) => {
                weight += u32::from(key_weight.value());
                signers.push(public_key);
            }
            None => skipped.push(account_hash)
        }
    }
    SigningPlan {
        account: account.account_hash(),
        signers,
        weight,
        deployment: account.action_thresholds().deployment().value(),
        key_management: account.action_thresholds().key_management().value(),
        skipped
    }
}

impl super::CasperClient {
    /// The account set by `ODRA_CASPER_LIVENET_ACCOUNT`, if any.
    pub fn account(&self) -> Option<AccountHash> {
        self.configuration.account
    }

    /// The initiator of the transactions this client builds: the configured account, or the
    /// active key's public key.
    pub fn initiator(&self) -> InitiatorAddr {
        match self.configuration.account {
            Some(account) => InitiatorAddr::AccountHash(account),
            None => InitiatorAddr::PublicKey(self.public_key())
        }
    }

    /// Where a transaction whose loaded keys do not reach `deployment` waits for the other
    /// signatures. Without one, such a transaction is refused before it is sent.
    pub fn set_signing_transport(&mut self, transport: Box<dyn SigningTransport>) {
        self.signing_transport = Some(transport);
        self.signing_transport_error = None;
        self.signing_transport_config = SigningTransportConfig::None;
    }

    /// The signing plan for the configured account, read from the node; `None` without
    /// `ODRA_CASPER_LIVENET_ACCOUNT`.
    pub fn signing_plan(&self) -> Result<Option<SigningPlan>> {
        block_on(self.signing_plan_async())
    }

    /// The signing plan for the configured account, read from the node; `None` without
    /// `ODRA_CASPER_LIVENET_ACCOUNT`.
    pub async fn signing_plan_async(&self) -> Result<Option<SigningPlan>> {
        let Some(account_hash) = self.configuration.account else {
            return Ok(None);
        };
        let account = self
            .account_info(AccountIdentifier::AccountHash(account_hash))
            .await?;
        let plan = signing_plan(&account, &self.configuration.secret_keys);
        for warning in plan.skipped_key_warnings() {
            log::warn(warning);
        }
        Ok(Some(plan))
    }

    /// The account behind `identifier`, read from the node.
    pub(crate) async fn account_info(&self, identifier: AccountIdentifier) -> Result<Account> {
        let result = retry_on_rate_limit("state_get_account_info", || {
            self.rpc_call::<GetAccountResult>(
                rpc::GET_ACCOUNT,
                rpc::params::get_account(&identifier)
            )
        })
        .await
        .map_err(|e| LivenetError::ClientError(format!("Couldn't read the account: {e}")))?;
        Ok(result.result.account)
    }

    /// The TTL of the next transaction: the configured one when it is sent directly, the node's
    /// `max_ttl` when it goes to the signing transport. Without a transport such a transaction is
    /// refused anyway, so the chainspec is not read for it.
    pub(crate) async fn ttl_for(&self, plan: Option<&SigningPlan>) -> TimeDiff {
        match plan {
            Some(plan) if !plan.reaches_deployment() && self.signing_transport.is_some() => {
                self.max_ttl().await
            }
            _ => self.configuration.ttl()
        }
    }

    /// The longest TTL the node accepts, `transactions.max_ttl` of its chainspec, read once per
    /// client; [DEFAULT_MAX_TTL] with a warning when the node does not tell.
    pub(crate) async fn max_ttl(&self) -> TimeDiff {
        if let Some(max_ttl) = *self.max_ttl.borrow() {
            return max_ttl;
        }
        let max_ttl = match self
            .chainspec_value()
            .await
            .and_then(|chainspec| Self::chainspec_max_ttl(&chainspec))
        {
            Ok(max_ttl) => max_ttl,
            Err(e) => {
                log::warn(format!(
                    "Couldn't read transactions.max_ttl from the node's chainspec ({}); using {}.",
                    e.error_message(),
                    DEFAULT_MAX_TTL
                ));
                DEFAULT_MAX_TTL
            }
        };
        *self.max_ttl.borrow_mut() = Some(max_ttl);
        max_ttl
    }

    /// Signs an unsigned transaction: with the active key, or, for the configured account, with
    /// every loaded key in the plan.
    pub(crate) fn sign_transaction(
        &self,
        mut transaction: Transaction,
        plan: Option<&SigningPlan>
    ) -> Transaction {
        match plan {
            None => transaction.sign(self.secret_key()),
            Some(plan) => {
                for key in &self.configuration.secret_keys {
                    if plan.signers.contains(&PublicKey::from(key)) {
                        transaction.sign(key);
                    }
                }
            }
        }
        transaction
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use casper_types::account::{ActionThresholds, AssociatedKeys, Weight};
    use casper_types::{AccessRights, NamedKeys, URef};

    fn key(n: u8) -> SecretKey {
        SecretKey::ed25519_from_bytes([n; 32]).unwrap()
    }

    fn hash(key: &SecretKey) -> AccountHash {
        PublicKey::from(key).to_account_hash()
    }

    /// An account owned by key 1 with keys 1, 2 and 3 weighing 1, 1 and 2.
    fn account(deployment: u8, key_management: u8) -> Account {
        let mut keys = AssociatedKeys::new(hash(&key(1)), Weight::new(1));
        keys.add_key(hash(&key(2)), Weight::new(1)).unwrap();
        keys.add_key(hash(&key(3)), Weight::new(2)).unwrap();
        Account::new(
            hash(&key(1)),
            NamedKeys::new(),
            URef::new([9; 32], AccessRights::READ_ADD_WRITE),
            keys,
            ActionThresholds::new(Weight::new(deployment), Weight::new(key_management)).unwrap()
        )
    }

    #[test]
    fn only_associated_keys_sign_and_their_weights_add_up() {
        // Key 4 is not an associated key, key 2 is loaded twice.
        let plan = signing_plan(&account(3, 4), &[key(4), key(2), key(3), key(2)]);
        assert_eq!(plan.account, hash(&key(1)));
        assert_eq!(
            plan.signers,
            vec![PublicKey::from(&key(2)), PublicKey::from(&key(3))]
        );
        assert_eq!(plan.weight, 3);
        assert_eq!((plan.deployment, plan.key_management), (3, 4));
        assert!(plan.reaches_deployment());
        assert_eq!(plan.missing_weight(), 0);
        assert_eq!(plan.skipped, vec![hash(&key(4))]);
    }

    #[test]
    fn a_removed_owner_key_is_left_out() {
        // Key 1's own account, with key 1 removed: keys 2 and 3 alone are its associated keys.
        let mut keys = AssociatedKeys::new(hash(&key(2)), Weight::new(1));
        keys.add_key(hash(&key(3)), Weight::new(1)).unwrap();
        let account = Account::new(
            hash(&key(1)),
            NamedKeys::new(),
            URef::new([9; 32], AccessRights::READ_ADD_WRITE),
            keys,
            ActionThresholds::new(Weight::new(2), Weight::new(2)).unwrap()
        );
        let plan = signing_plan(&account, &[key(1), key(2), key(3)]);
        assert_eq!(plan.account, hash(&key(1)));
        assert_eq!(
            plan.signers,
            vec![PublicKey::from(&key(2)), PublicKey::from(&key(3))]
        );
        assert!(plan.reaches_deployment());
        assert_eq!(plan.skipped, vec![hash(&key(1))]);
        let warnings = plan.skipped_key_warnings();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains(&hash(&key(1)).to_formatted_string()));
        assert!(warnings[0].contains("is not an associated key of account"));
        let owner_only = signing_plan(&account, &[key(1)]);
        assert!(owner_only.signers.is_empty());
        assert_eq!(owner_only.missing_weight(), 2);
    }

    #[test]
    fn the_signing_transport_is_read_from_its_variable() {
        assert_eq!(
            SigningTransportConfig::parse("").unwrap(),
            SigningTransportConfig::None
        );
        assert_eq!(
            SigningTransportConfig::parse("none").unwrap(),
            SigningTransportConfig::None
        );
        assert_eq!(
            SigningTransportConfig::parse(" cspr-cloud\n").unwrap(),
            SigningTransportConfig::CsprCloud
        );
        let offline = SigningTransportConfig::parse("offline:/tmp/sigs").unwrap();
        assert_eq!(
            offline,
            SigningTransportConfig::Offline(PathBuf::from("/tmp/sigs"))
        );
        assert_eq!(offline.to_env_value(), "offline:/tmp/sigs");
        for wrong in ["offline:", "offline", "csprcloud", "file:/tmp"] {
            let error = SigningTransportConfig::parse(wrong).unwrap_err();
            assert!(
                error
                    .error_message()
                    .contains("must be none, cspr-cloud or offline:<dir>"),
                "{wrong}"
            );
        }
    }

    #[test]
    fn an_offline_transport_creates_its_directory_and_says_where_the_file_is() {
        let dir = std::env::temp_dir().join(format!("odra-offline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = SigningTransportConfig::Offline(dir.clone());
        assert!(config.transport("casper-net-1", None).unwrap().is_some());
        assert!(dir.is_dir());
        let instructions = config.instructions("ab12").unwrap();
        assert!(
            instructions.contains(&dir.join("ab12.json").display().to_string()),
            "{instructions}"
        );
        assert!(
            instructions.contains("cargo odra tx sign"),
            "{instructions}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(SigningTransportConfig::None
            .transport("casper-net-1", None)
            .unwrap()
            .is_none());
        assert_eq!(SigningTransportConfig::None.instructions("ab12"), None);
    }

    #[cfg(feature = "cspr-cloud")]
    #[test]
    fn cspr_cloud_needs_a_token_and_a_public_chain() {
        let config = SigningTransportConfig::CsprCloud;
        let no_token = config.transport("casper-test", None).err().unwrap();
        assert!(no_token.contains("CSPR_CLOUD_AUTH_TOKEN"), "{no_token}");
        assert!(no_token.contains("offline:<dir>"), "{no_token}");
        let local = config.transport("casper-net-1", Some("t")).err().unwrap();
        assert!(local.contains("not casper-net-1"), "{local}");
        assert!(config
            .transport("casper-test", Some("t"))
            .unwrap()
            .is_some());
        assert!(config
            .instructions("ab12")
            .unwrap()
            .contains("cargo odra tx sign ab12"));
    }

    #[test]
    fn a_round_limit_is_taken_and_the_one_before_comes_back() {
        let _serial = ROUNDS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let plan = below_deployment();
        {
            let _outer = limit_signing_rounds(1, "outer");
            {
                let _inner = limit_signing_rounds(0, "inner");
                let error = take_signing_round(&plan).unwrap_err().error_message();
                assert!(
                    error.starts_with("Refused before sending: inner."),
                    "{error}"
                );
                assert!(error.contains("weigh 1 of the 3"), "{error}");
            }
            take_signing_round(&plan).unwrap();
            let error = take_signing_round(&plan).unwrap_err().error_message();
            assert!(error.contains("outer"), "{error}");
        }
        // No limit any more.
        take_signing_round(&plan).unwrap();
        take_signing_round(&plan).unwrap();
    }

    #[test]
    fn keys_below_deployment_are_a_multisig() {
        let plan = signing_plan(&account(3, 4), &[key(2)]);
        assert!(!plan.reaches_deployment());
        assert_eq!(plan.missing_weight(), 2);
        let none = signing_plan(&account(1, 1), &[key(5)]);
        assert!(none.signers.is_empty());
        assert_eq!(none.weight, 0);
        assert!(!none.reaches_deployment());
    }

    /// A node that answers every `info_get_chainspec` with `chainspec_toml` and counts them.
    fn chainspec_node(
        chainspec_toml: &str
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = count.clone();
        let raw = casper_types::ChainspecRawBytes::new(
            casper_types::bytesrepr::Bytes::from(chainspec_toml.as_bytes().to_vec()),
            None,
            None
        );
        let result = serde_json::json!({ "api_version": "2.0.0", "chainspec_bytes": raw });
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap();
                        }
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let answer = serde_json::json!({
                    "jsonrpc": "2.0", "id": request["id"], "result": result
                })
                .to_string();
                let mut stream = stream;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });
        (url, count)
    }

    fn client_of(node: &str) -> crate::casper_client::CasperClient {
        use crate::casper_client::configuration::CasperClientConfiguration;
        let mut client = crate::casper_client::CasperClient::new(CasperClientConfiguration {
            node_address: node.to_string(),
            events_url: format!("{node}/events"),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![key(2)],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: None,
            account: Some(hash(&key(1))),
            signing_transport: Default::default()
        });
        client.set_signing_transport(Box::new(odra_casper_signing::FileTransport::new(
            std::env::temp_dir()
        )));
        client
    }

    fn below_deployment() -> SigningPlan {
        signing_plan(&account(3, 4), &[key(2)])
    }

    #[test]
    fn max_ttl_is_read_from_the_chainspec() {
        let toml: toml::Value = toml::from_str("[transactions]\nmax_ttl = '90 minutes'\n").unwrap();
        assert_eq!(
            crate::casper_client::CasperClient::chainspec_max_ttl(&toml).unwrap(),
            TimeDiff::from_seconds(5400)
        );
        let none: toml::Value = toml::from_str("[core]\nera_duration = '2 hours'\n").unwrap();
        assert!(crate::casper_client::CasperClient::chainspec_max_ttl(&none).is_err());
    }

    #[test]
    fn a_transaction_for_the_transport_gets_the_node_max_ttl_read_once() {
        let (node, requests) = chainspec_node("[transactions]\nmax_ttl = '90 minutes'\n");
        let client = client_of(&node);
        let plan = below_deployment();
        assert_eq!(
            block_on(client.ttl_for(Some(&plan))),
            TimeDiff::from_seconds(5400)
        );
        assert_eq!(
            block_on(client.ttl_for(Some(&plan))),
            TimeDiff::from_seconds(5400)
        );
        assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1);
        // A direct send keeps the configured TTL.
        let direct = signing_plan(&account(1, 1), &[key(2)]);
        assert_eq!(
            block_on(client.ttl_for(Some(&direct))),
            TimeDiff::from_seconds(300)
        );
    }

    #[test]
    fn without_a_max_ttl_from_the_node_it_is_two_hours() {
        // A chainspec without transactions.max_ttl, then no node at all.
        let (node, _) = chainspec_node("[core]\nera_duration = '2 hours'\n");
        assert_eq!(
            block_on(client_of(&node).ttl_for(Some(&below_deployment()))),
            DEFAULT_MAX_TTL
        );
        assert_eq!(
            block_on(client_of("http://127.0.0.1:9").ttl_for(Some(&below_deployment()))),
            DEFAULT_MAX_TTL
        );
    }
}
