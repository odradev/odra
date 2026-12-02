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
use crate::utils::{block_on, retry_on_rate_limit};
use casper_client::rpcs::results::GetAccountResult;
use casper_client::rpcs::AccountIdentifier;
use casper_types::account::{Account, AccountHash};
use casper_types::{InitiatorAddr, PublicKey, SecretKey, TimeDiff, Transaction};
use odra_casper_signing::SigningTransport;

/// The longest TTL a Casper 2.x node accepts. A transaction handed to a [SigningTransport] gets
/// it, so the other signers have as much time as possible.
pub const MAX_TTL: TimeDiff = TimeDiff::from_seconds(2 * 60 * 60);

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
    pub key_management: u8
}

impl SigningPlan {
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
    let mut weight = 0u32;
    for key in keys {
        let public_key = PublicKey::from(key);
        if signers.contains(&public_key) {
            continue;
        }
        if let Some(key_weight) = account.associated_keys().get(&public_key.to_account_hash()) {
            weight += u32::from(key_weight.value());
            signers.push(public_key);
        }
    }
    SigningPlan {
        account: account.account_hash(),
        signers,
        weight,
        deployment: account.action_thresholds().deployment().value(),
        key_management: account.action_thresholds().key_management().value()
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
        Ok(Some(signing_plan(
            &account,
            &self.configuration.secret_keys
        )))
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

    /// The TTL of the next transaction: the configured one when it is sent directly, the maximum
    /// when it goes to a signing transport.
    pub(crate) fn ttl_for(&self, plan: Option<&SigningPlan>) -> TimeDiff {
        match plan {
            Some(plan) if !plan.reaches_deployment() => MAX_TTL,
            _ => self.configuration.ttl()
        }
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
}
