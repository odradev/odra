//! Transactions that run as an account other than the signing key (`ODRA_CASPER_LIVENET_ACCOUNT`).
//!
//! The account's associated keys sign, and the transaction counts their weights against the
//! account's `deployment` threshold. When the keys loaded here weigh enough, the transaction is
//! sent as usual; when they do not, it goes to the [SigningTransport] set on the client (e.g.
//! CSPR.cloud, which sends it once the other signers add their approvals) and the client waits
//! for it until it expires.

use crate::casper_client::rpc;
use crate::casper_client::Result;
use crate::error::LivenetError;
use crate::log;
use crate::utils::{block_on, retry_on_rate_limit};
use casper_client::rpcs::results::GetAccountResult;
use casper_client::rpcs::AccountIdentifier;
use casper_types::account::{Account, AccountHash};
use casper_types::{InitiatorAddr, PublicKey, SecretKey, TimeDiff, Transaction};
use odra_casper_signing::SigningTransport;

/// The longest TTL a node accepts when its chainspec cannot be read: `transactions.max_ttl` of the
/// Casper 2.x chainspec. A transaction handed to a [SigningTransport] gets the node's `max_ttl`,
/// so the other signers have as much time as possible.
pub const DEFAULT_MAX_TTL: TimeDiff = TimeDiff::from_seconds(2 * 60 * 60);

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
            account: Some(hash(&key(1)))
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
