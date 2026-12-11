//! Validator-related methods.

use crate::casper_client::rpc;
use crate::utils::block_on;
use casper_client::rpcs::results::GetAuctionInfoResult;
use casper_types::system::auction::ValidatorBid;
use casper_types::system::auction::{BidAddr, BidKind};
use casper_types::{Key, PublicKey, StoredValue, U512};
use odra_core::prelude::*;

/// Validator-related methods implementation for CasperClient.
impl super::CasperClient {
    pub fn get_validator(&self, index: usize) -> PublicKey {
        block_on(self.get_validator_async(index))
    }

    pub async fn get_validator_async(&self, index: usize) -> PublicKey {
        let auction_info = self
            .rpc_call::<GetAuctionInfoResult>(rpc::GET_AUCTION_INFO, None)
            .await;
        let auction_info = auction_info.unwrap_or_else(|e| {
            panic!(
                "Couldn't get auction info from node: {:?}, reason: {:?}",
                self.configuration.node_address(),
                e
            )
        });
        let auction_info = auction_info.result;
        let validator = auction_info
            .auction_state
            .era_validators()
            .nth(0)
            .unwrap_or_else(|| panic!("Couldn't get auction state",))
            .validator_weights()
            .nth(index)
            .unwrap_or_else(|| panic!("Validator index {} out of bounds", index))
            .public_key();
        validator.clone()
    }

    pub fn delegated_amount(&self, delegator: Address, validator: PublicKey) -> U512 {
        block_on(self.delegated_amount_async(delegator, validator))
    }

    /// The stake `delegator` delegated to `validator`, zero if it has none.
    ///
    /// An account delegates with its public key (`casper-client`, wallets, the native `delegate`
    /// transaction), so its bid is under `BidAddr::DelegatedAccount`. A contract delegates from its
    /// main purse (`ContractEnv::delegate`), so its bid is under `BidAddr::DelegatedPurse`.
    pub async fn delegated_amount_async(&self, delegator: Address, validator: PublicKey) -> U512 {
        let validator = validator.to_account_hash();
        let bid_addr = match delegator {
            Address::Account(account_hash) => BidAddr::DelegatedAccount {
                validator,
                delegator: account_hash
            },
            Address::Contract(_) => {
                let purse_uref = match self.get_main_purse(&delegator).await {
                    Ok(uref) => uref,
                    Err(_) => return U512::zero()
                };
                BidAddr::DelegatedPurse {
                    validator,
                    delegator: purse_uref.addr()
                }
            }
        };
        let key = Key::BidAddr(bid_addr);

        let stored_value = self.query_global_state_maybe(key, None).await;
        match stored_value {
            Ok(None) => U512::zero(),
            Ok(Some(StoredValue::BidKind(bid_kind))) => {
                bid_kind.staked_amount().unwrap_or_default()
            }
            Ok(Some(_)) => panic!(
                "Couldn't get delegated amount for address: {:?}",
                delegator.to_formatted_string()
            ),
            Err(e) => panic!(
                "Couldn't get delegated amount for address: {:?}: {}",
                delegator.to_formatted_string(),
                e.error_message()
            )
        }
    }

    /// The bid of `validator`, `None` if it has no validator bid, read like the wasm
    /// environment reads it (the `BidAddr::Validator` key).
    pub fn get_validator_info(&self, validator: PublicKey) -> Option<ValidatorBid> {
        block_on(self.get_validator_info_async(validator))
    }

    /// The bid of `validator`, `None` if it has no validator bid, read like the wasm
    /// environment reads it (the `BidAddr::Validator` key).
    pub async fn get_validator_info_async(&self, validator: PublicKey) -> Option<ValidatorBid> {
        let key = Key::BidAddr(BidAddr::Validator(validator.to_account_hash()));
        match self.query_global_state_maybe(key, None).await {
            Ok(Some(StoredValue::BidKind(BidKind::Validator(bid)))) => Some(*bid),
            Ok(_) => None,
            Err(e) => panic!(
                "Couldn't get validator info for {}: {}",
                validator.to_hex_string(),
                e.error_message()
            )
        }
    }

    pub fn auction_delay(&self) -> u64 {
        block_on(self.auction_delay_async())
    }

    pub async fn auction_delay_async(&self) -> u64 {
        let chainspec = self.chainspec().await;

        let auction_delay = chainspec
            .get("core")
            .unwrap_or_else(|| panic!("Couldn't get auction from chainspec"))
            .get("auction_delay")
            .unwrap_or_else(|| {
                panic!("Couldn't get era_delay from chainspec");
            });

        let era_duration = Self::era_duration(&chainspec)
            .unwrap_or_else(|e| panic!("Failed to get era_duration: {}", e));

        let auction_delay_int = auction_delay.as_integer().unwrap_or_else(|| {
            panic!(
                "auction_delay is not an integer in chainspec: {:?}",
                auction_delay
            )
        });
        era_duration * auction_delay_int as u64
    }

    pub fn unbonding_delay(&self) -> u64 {
        block_on(self.unbonding_delay_async())
    }

    pub async fn unbonding_delay_async(&self) -> u64 {
        let chainspec = self.chainspec().await;

        let unbonding_delay = chainspec
            .get("core")
            .unwrap_or_else(|| panic!("Couldn't get core from chainspec"))
            .get("unbonding_delay")
            .unwrap_or_else(|| {
                panic!("Couldn't get unbonding_delay from chainspec");
            });

        let era_duration = Self::era_duration(&chainspec)
            .unwrap_or_else(|e| panic!("Failed to get era_duration: {}", e));

        let unbonding_delay_int = unbonding_delay.as_integer().unwrap_or_else(|| {
            panic!(
                "unbonding_delay is not an integer in chainspec: {:?}",
                unbonding_delay
            )
        });
        unbonding_delay_int as u64 * era_duration
    }
}

#[cfg(test)]
mod tests {
    //! The client is pinned to a fixed state root hash and every response is put in its query
    //! cache first, so nothing reaches the node. A query the cache cannot answer goes to
    //! `localhost:1` and fails.
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::CasperClient;
    use casper_types::account::{Account, AccountHash};
    use casper_types::contracts::ContractPackageHash;
    use casper_types::system::auction::{BidAddr, BidKind, DelegatorBid, DelegatorKind};
    use casper_types::{
        AccessRights, CLValue, Digest, Key, NamedKeys, PublicKey, SecretKey, StoredValue, URef,
        U512
    };
    use odra_core::prelude::*;

    const ACCOUNT_HASH: AccountHash = AccountHash::new([5; 32]);
    const CONTRACT: Address = Address::Contract(ContractPackageHash::new([6; 32]));

    fn pinned() -> Digest {
        Digest::hash(b"pinned")
    }

    fn client() -> CasperClient {
        CasperClient::new(CasperClientConfiguration {
            node_address: "http://localhost:1".to_string(),
            events_url: "http://localhost:1/events".to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: Some(pinned()),
            account: None,
            signing_transport: Default::default()
        })
    }

    fn seed(client: &CasperClient, key: Key, value: Option<StoredValue>) {
        client.cache_global_state(pinned(), key, vec![], value);
    }

    fn validator() -> PublicKey {
        PublicKey::from(&SecretKey::ed25519_from_bytes([40; 32]).unwrap())
    }

    fn delegator_public_key() -> PublicKey {
        PublicKey::from(&SecretKey::ed25519_from_bytes([5; 32]).unwrap())
    }

    fn purse(seed: u8) -> URef {
        URef::new([seed; 32], AccessRights::READ_ADD_WRITE)
    }

    fn delegator_bid(kind: DelegatorKind, amount: u64, purse: URef) -> Option<StoredValue> {
        let bid = DelegatorBid::unlocked(kind, U512::from(amount), purse, validator());
        Some(StoredValue::BidKind(BidKind::Delegator(Box::new(bid))))
    }

    #[test]
    fn account_delegated_amount_is_its_public_key_delegation() {
        let client = client();
        let account_hash = delegator_public_key().to_account_hash();
        let account = Address::Account(account_hash);
        // The account's main purse holds a purse delegation too; the public key one is read.
        seed(
            &client,
            account.as_key(),
            Some(StoredValue::Account(Account::create(
                account_hash,
                NamedKeys::new(),
                purse(5)
            )))
        );
        seed(
            &client,
            Key::BidAddr(BidAddr::DelegatedAccount {
                validator: validator().to_account_hash(),
                delegator: account_hash
            }),
            delegator_bid(
                DelegatorKind::PublicKey(delegator_public_key()),
                250,
                purse(9)
            )
        );
        seed(
            &client,
            Key::BidAddr(BidAddr::DelegatedPurse {
                validator: validator().to_account_hash(),
                delegator: purse(5).addr()
            }),
            delegator_bid(DelegatorKind::Purse(purse(5).addr()), 100, purse(5))
        );
        assert_eq!(
            client.delegated_amount(account, validator()),
            U512::from(250)
        );
    }

    #[test]
    fn account_without_a_delegation_has_zero() {
        let client = client();
        seed(
            &client,
            Key::BidAddr(BidAddr::DelegatedAccount {
                validator: validator().to_account_hash(),
                delegator: ACCOUNT_HASH
            }),
            None
        );
        assert_eq!(
            client.delegated_amount(Address::Account(ACCOUNT_HASH), validator()),
            U512::zero()
        );
    }

    #[test]
    fn contract_delegated_amount_is_its_main_purse_delegation() {
        let client = client();
        seed(
            &client,
            CONTRACT.as_key(),
            Some(StoredValue::CLValue(CLValue::from_t(purse(7)).unwrap()))
        );
        seed(
            &client,
            Key::BidAddr(BidAddr::DelegatedPurse {
                validator: validator().to_account_hash(),
                delegator: purse(7).addr()
            }),
            delegator_bid(DelegatorKind::Purse(purse(7).addr()), 300, purse(7))
        );
        assert_eq!(
            client.delegated_amount(CONTRACT, validator()),
            U512::from(300)
        );
    }
}
