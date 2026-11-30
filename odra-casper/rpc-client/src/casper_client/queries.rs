//! Query methods for interacting with Casper node state.

use crate::casper_client::Result;
use crate::error::LivenetError::{ClientError, DictQueryError};
use crate::log;
use crate::utils::block_on;
use crate::utils::{extract_stored_value, retry_on_rate_limit, RateLimited};
use casper_client::cli::{get_account, get_dictionary_item, CliError, DictionaryItemStrParams};
use casper_client::rpcs::results::{GetDeployResult, GetTransactionResult};
use casper_client::rpcs::GlobalStateIdentifier;
use casper_client::{get_balance, get_deploy, get_transaction, query_global_state};
use casper_types::bytesrepr::{deserialize_from_slice, Bytes};
use casper_types::StoredValue::CLValue;
use casper_types::{
    CLTyped, DeployHash, EntityAddr, Key, StoredValue, TransactionHash, URef, U512
};
use odra_core::casper_event_standard::EVENTS_LENGTH;
use odra_core::consts::{CONTRACT_MAIN_PURSE, EVENTS, RESULT_KEY, STATE_KEY};
use odra_core::prelude::*;

/// Query methods implementation for CasperClient.
impl super::CasperClient {
    /// Gets a value from the Odra storage (`state` dictionary).
    ///
    /// `Ok(None)` means the node has no such value; `Err` means the node could not be asked.
    pub fn get_value(&self, address: &Address, key: &[u8]) -> Result<Option<Bytes>> {
        block_on(self.get_value_async(address, key))
    }

    /// Gets a value from the Odra storage (`state` dictionary)
    pub async fn get_value_async(&self, address: &Address, key: &[u8]) -> Result<Option<Bytes>> {
        self.get_dictionary_value_async(address, STATE_KEY, key)
            .await
    }

    /// Gets a value from a named key of an account or a contract.
    ///
    /// `Ok(None)` means the node has no such value; `Err` means the node could not be asked.
    pub fn get_named_value(&self, address: &Address, name: &str) -> Result<Option<Bytes>> {
        block_on(self.get_named_value_async(address, name))
    }

    /// Gets a value from a named key of an account or a contract
    pub async fn get_named_value_async(
        &self,
        address: &Address,
        name: &str
    ) -> Result<Option<Bytes>> {
        let entity_hash = self.entity_addr(address).await?;
        let stored_value = self
            .query_global_state_maybe(Key::Hash(entity_hash.value()), Some(name.to_string()))
            .await?;
        match stored_value {
            None => Ok(None),
            Some(CLValue(value)) => Ok(Some(Bytes::from(value.inner_bytes().as_slice()))),
            Some(value) => Err(ClientError(format!(
                "Couldn't get {} from {:?}, instead of CLValue got {:?}",
                name,
                address.to_formatted_string(),
                value
            )))
        }
    }

    /// Gets a value from a result key
    pub async fn get_proxy_result(&self) -> Bytes {
        let stored_value = self
            .query_global_state_maybe(self.caller().as_key(), Some(RESULT_KEY.to_string()))
            .await;

        match stored_value {
            Ok(Some(sv)) => extract_stored_value(sv),
            Ok(None) => {
                log::error(format!(
                    "Couldn't query {} from {:?}, instead of CLValue got None",
                    RESULT_KEY,
                    self.caller().to_formatted_string()
                ));
                Bytes::new()
            }
            Err(e) => {
                log::error(format!(
                    "Couldn't query {} from {:?}: {}",
                    RESULT_KEY,
                    self.caller().to_formatted_string(),
                    e.error_message()
                ));
                Bytes::new()
            }
        }
    }

    /// Gets a value from a named dictionary.
    ///
    /// `Ok(None)` means the node has no such value; `Err` means the node could not be asked.
    pub fn get_dictionary_value(
        &self,
        address: &Address,
        dictionary_name: &str,
        key: &[u8]
    ) -> Result<Option<Bytes>> {
        block_on(self.get_dictionary_value_async(address, dictionary_name, key))
    }

    /// Gets a value from a named dictionary
    pub async fn get_dictionary_value_async(
        &self,
        address: &Address,
        dictionary_name: &str,
        key: &[u8]
    ) -> Result<Option<Bytes>> {
        let key = String::from_utf8(key.to_vec())
            .map_err(|_| ClientError(format!("Couldn't convert key to string: {:?}", key)))?;
        self.query_dict(address, dictionary_name.to_string(), key)
            .await
    }

    /// The number of native events the contract at `address` emitted in transactions sent by this
    /// client.
    ///
    /// Native events are Casper messages: their payload is only in the execution result of the
    /// emitting transaction, so the client can only know about the transactions it sent itself.
    /// Events emitted before this client was created, or by someone else, are not counted. A
    /// message belongs to the entity that emitted it and an upgrade installs a new entity, so the
    /// events of every version of the contract are counted, oldest version first.
    pub fn native_events_count(&self, address: &Address) -> Result<u32> {
        block_on(self.native_events_count_async(address))
    }

    /// The number of native events the contract at `address` emitted in transactions sent by this
    /// client, see [Self::native_events_count].
    pub async fn native_events_count_async(&self, address: &Address) -> Result<u32> {
        let entity_addrs = self.entity_addrs(address).await?;
        Ok(self.recorded_native_events_count(&entity_addrs) as u32)
    }

    /// The `index`-th native event the contract at `address` emitted in transactions sent by this
    /// client; `Ok(None)` past the end. See [Self::native_events_count].
    pub fn get_native_event(&self, address: &Address, index: u32) -> Result<Option<Bytes>> {
        block_on(self.get_native_event_async(address, index))
    }

    /// The `index`-th native event the contract at `address` emitted in transactions sent by this
    /// client, see [Self::get_native_event].
    pub async fn get_native_event_async(
        &self,
        address: &Address,
        index: u32
    ) -> Result<Option<Bytes>> {
        let entity_addrs = self.entity_addrs(address).await?;
        Ok(self.recorded_native_event(&entity_addrs, index as usize))
    }

    /// Whether a contract package is stored at `address`: `Ok(false)` for an account or a hash
    /// the node does not know, `Err` when the node could not be asked.
    pub fn has_contract(&self, address: &Address) -> Result<bool> {
        block_on(self.has_contract_async(address))
    }

    /// Whether a contract package is stored at `address`, see [Self::has_contract].
    pub async fn has_contract_async(&self, address: &Address) -> Result<bool> {
        if !address.is_contract() {
            return Ok(false);
        }
        let value = self
            .query_global_state_maybe(address.as_key(), None)
            .await?;
        Ok(matches!(
            value,
            Some(StoredValue::SmartContract(_) | StoredValue::ContractPackage(_))
        ))
    }

    /// Returns the balance of the account.
    pub fn get_balance(&self, address: &Address) -> Result<U512> {
        block_on(self.get_balance_async(address))
    }

    /// Returns the balance of the account.
    pub async fn get_balance_async(&self, address: &Address) -> Result<U512> {
        let main_purse = self.get_main_purse(address).await?;
        let state_root_hash = self.get_state_root_hash_digest().await?;
        let response = retry_on_rate_limit("state_get_balance", || {
            get_balance(
                self.rpc_id_typed(),
                self.configuration.node_address(),
                self.configuration.verbosity_typed(),
                state_root_hash,
                main_purse
            )
        })
        .await
        .map_err(|e| {
            ClientError(format!(
                "Couldn't get balance for address: {:?}, error: {}",
                address.to_formatted_string(),
                e
            ))
        })?;
        Ok(response.result.balance_value)
    }

    /// Gets an uref for a main purse of an account or a contract.
    pub async fn get_main_purse(&self, address: &Address) -> Result<URef> {
        let maybe_purse_uref = self
            .query_global_state_maybe(address.as_key(), None)
            .await?;
        let purse_uref_value = maybe_purse_uref.ok_or_else(|| {
            ClientError(format!(
                "Couldn't get purse uref for address: {:?}",
                address.to_formatted_string()
            ))
        })?;

        match purse_uref_value {
            CLValue(value) => value.into_t().map_err(|e| {
                ClientError(format!(
                    "Failed to convert CLValue to URef for address: {:?}, error: {:?}",
                    address.to_formatted_string(),
                    e
                ))
            }),
            StoredValue::AddressableEntity(entity) => Ok(entity.main_purse()),
            StoredValue::Account(account) => Ok(account.main_purse()),
            StoredValue::ContractPackage(contract_package) => {
                let last_version = contract_package.current_contract_hash().ok_or_else(|| {
                    ClientError(format!(
                        "Contract package has no current contract hash for address: {:?}",
                        address.to_formatted_string()
                    ))
                })?;
                let maybe_contract = self
                    .query_global_state_maybe(Key::Hash(last_version.value()), None)
                    .await?;
                let contract_value = maybe_contract.ok_or_else(|| {
                    ClientError(format!(
                        "Couldn't get contract for address: {:?}",
                        address.to_formatted_string()
                    ))
                })?;
                match contract_value {
                    StoredValue::Contract(contract) => {
                        let purse_key =
                            contract
                                .named_keys()
                                .get(CONTRACT_MAIN_PURSE)
                                .ok_or_else(|| {
                                    ClientError(format!(
                                        "Contract missing {} named key for address: {:?}",
                                        CONTRACT_MAIN_PURSE,
                                        address.to_formatted_string()
                                    ))
                                })?;
                        purse_key.into_uref().ok_or_else(|| {
                            ClientError(format!(
                                "{} named key is not a URef for address: {:?}",
                                CONTRACT_MAIN_PURSE,
                                address.to_formatted_string()
                            ))
                        })
                    }
                    _ => Err(ClientError(format!(
                        "Couldn't get main purse for address: {:?}",
                        address.to_formatted_string()
                    )))
                }
            }
            _ => Err(ClientError(format!(
                "Getting main purse is not supported for: {:?}",
                purse_uref_value
            )))
        }
    }

    /// Get the event bytes from storage
    pub fn get_event(&self, contract_address: &Address, index: u32) -> Result<Bytes> {
        block_on(self.get_event_async(contract_address, index))
    }

    /// Get the event bytes from storage
    pub async fn get_event_async(&self, contract_address: &Address, index: u32) -> Result<Bytes> {
        self.query_dict(contract_address, EVENTS.to_string(), index.to_string())
            .await?
            .ok_or_else(|| {
                ClientError(format!(
                    "No event at index {index} for contract {}",
                    contract_address.to_formatted_string()
                ))
            })
    }

    /// Get the events count from storage.
    ///
    /// `Ok(None)` when the contract has no events dictionary.
    pub fn events_count(&self, contract_address: &Address) -> Result<Option<u32>> {
        block_on(self.events_count_async(contract_address))
    }

    /// Get the events count from storage
    pub async fn events_count_async(&self, contract_address: &Address) -> Result<Option<u32>> {
        let bytes = self
            .get_named_value_async(contract_address, EVENTS_LENGTH)
            .await?;
        bytes
            .map(|bytes| {
                deserialize_from_slice(&bytes).map_err(|_| {
                    ClientError(format!(
                        "Couldn't deserialize events count for contract: {:?}, bytes: {:?}",
                        contract_address, bytes
                    ))
                })
            })
            .transpose()
    }

    /// Query the node for the transaction state.
    pub async fn get_transaction(
        &self,
        transaction_hash: TransactionHash
    ) -> Result<GetTransactionResult> {
        let t = get_transaction(
            self.rpc_id_typed(),
            self.configuration.node_address(),
            self.configuration.verbosity_typed(),
            transaction_hash,
            true
        )
        .await
        .map_err(|e| {
            log::error(format!("Couldn't get transaction: {:?}", e));
            ClientError(format!(
                "Couldn't get transaction: {}",
                transaction_hash.to_hex_string()
            ))
        })?;
        Ok(t.result)
    }

    /// Query the node for the transaction state.
    pub async fn get_deploy(&self, deploy_hash: DeployHash) -> Result<GetDeployResult> {
        let t = get_deploy(
            self.rpc_id_typed(),
            self.configuration.node_address(),
            self.configuration.verbosity_typed(),
            deploy_hash,
            true
        )
        .await
        .map_err(|e| {
            log::error(format!("Couldn't get deploy: {:?}", e));
            ClientError(format!(
                "Couldn't get deploy: {}",
                deploy_hash.to_hex_string()
            ))
        })?;
        Ok(t.result)
    }

    /// Discover the contract address by name.
    pub(crate) async fn get_contract_address(&self, key_name: &str) -> Result<Address> {
        let rpc_id = self.rpc_id();
        let public_key = self.public_key().to_hex_string();
        let result = retry_on_rate_limit("state_get_account_info", || {
            get_account(
                &rpc_id,
                self.configuration.node_address(),
                self.configuration.verbosity(),
                "",
                &public_key
            )
        })
        .await
        .map_err(|e| {
            ClientError(format!(
                "Couldn't get entity for key: {:?}, reason: {}",
                key_name, e
            ))
        })?;
        let account = result.result.account;

        let key = account.named_keys().get(key_name).ok_or_else(|| {
            ClientError(format!(
                "Couldn't get named key {:?} for account: {:?}",
                key_name,
                self.public_key().to_hex_string()
            ))
        })?;

        let package_hash = key.into_package_hash().ok_or_else(|| {
            ClientError(format!(
                "Couldn't get package hash from key {:?} for account: {:?}",
                key_name,
                self.public_key().to_hex_string()
            ))
        })?;

        Ok(Address::from(package_hash))
    }

    /// Resolves the current entity of the contract package at `address`.
    ///
    /// Served from the query cache within one state root hash, so a burst of reads from one
    /// contract resolves it once.
    /// The contract package at `address`, a Casper 2.0 package or a legacy one.
    async fn package(&self, address: &Address) -> Result<StoredValue> {
        self.query_global_state_maybe(address.as_key(), None)
            .await?
            .ok_or_else(|| {
                ClientError(format!(
                    "No contract found at {}",
                    address.to_formatted_string()
                ))
            })
    }

    /// The entities of every version of the contract at `address`, oldest first, the current one
    /// last. A native event belongs to the entity that emitted it, and an upgrade installs a new
    /// entity.
    async fn entity_addrs(&self, address: &Address) -> Result<Vec<EntityAddr>> {
        match self.package(address).await? {
            StoredValue::SmartContract(package) => Ok(package
                .versions()
                .contract_hashes()
                .map(|hash| EntityAddr::SmartContract(hash.value()))
                .collect()),
            StoredValue::ContractPackage(package) => Ok(package
                .versions()
                .values()
                .map(|hash| EntityAddr::SmartContract(hash.value()))
                .collect()),
            other => Err(ClientError(format!(
                "Expected a contract package at {}, found {:?}",
                address.to_formatted_string(),
                other
            )))
        }
    }

    async fn entity_addr(&self, address: &Address) -> Result<EntityAddr> {
        let entity_addr_value = self.package(address).await?;
        match entity_addr_value {
            StoredValue::SmartContract(package) => package
                .current_entity_hash()
                .map(|hash| EntityAddr::SmartContract(hash.value()))
                .ok_or_else(|| {
                    ClientError(format!(
                        "Contract package {} has no current entity",
                        address.to_formatted_string()
                    ))
                }),
            StoredValue::ContractPackage(package) => package
                .current_contract_hash()
                .map(|hash| EntityAddr::SmartContract(hash.value()))
                .ok_or_else(|| {
                    ClientError(format!(
                        "Contract package {} has no current contract hash",
                        address.to_formatted_string()
                    ))
                }),
            other => Err(ClientError(format!(
                "Expected a contract package at {}, found {:?}",
                address.to_formatted_string(),
                other
            )))
        }
    }

    /// Query the node for the dictionary item of a contract or an account.
    async fn query_dict(
        &self,
        address: &Address,
        dictionary_name: String,
        dictionary_item_key: String
    ) -> Result<Option<Bytes>> {
        let entity_addr = self.entity_addr(address).await?;
        let hash_addr = Key::Hash(entity_addr.value()).to_formatted_string();
        let state_root_hash_digest = self.get_state_root_hash_digest().await?;
        let cache_key = (
            hash_addr.clone(),
            dictionary_name.clone(),
            dictionary_item_key.clone()
        );
        if let Some(cached) = self.cached_dictionary_item(state_root_hash_digest, &cache_key) {
            return Ok(cached);
        }
        let state_root_hash = base16::encode_lower(&state_root_hash_digest);
        let rpc_id = self.rpc_id();
        let r = retry_on_rate_limit("state_get_dictionary_item", || {
            get_dictionary_item(
                &rpc_id,
                self.configuration.node_address(),
                self.configuration.verbosity(),
                &state_root_hash,
                DictionaryItemStrParams::ContractNamedKey {
                    hash_addr: &hash_addr,
                    dictionary_name: &dictionary_name,
                    dictionary_item_key: &dictionary_item_key
                }
            )
        })
        .await;

        let result = match r {
            Ok(result) => result,
            // The node answered and has no such item: a legitimate miss.
            Err(CliError::Core(e @ casper_client::Error::ResponseIsRpcError { .. }))
                if !e.is_rate_limited() =>
            {
                log::debug(format!(
                    "state_get_dictionary_item({dictionary_name}, {dictionary_item_key}): {e}"
                ));
                self.cache_dictionary_item(state_root_hash_digest, cache_key, None);
                return Ok(None);
            }
            Err(e) => return Err(ClientError(e.to_string()))
        };
        let stored_value = result.result.stored_value;
        let cl_value = stored_value.into_cl_value().ok_or(DictQueryError)?;

        // Note: this is for compatibility with CEP18 named keys.
        let bytes = if cl_value.cl_type() == &<Vec<u8> as CLTyped>::cl_type() {
            cl_value.into_t().map_err(|_| DictQueryError)?
        } else {
            Bytes::from(cl_value.inner_bytes().to_vec())
        };
        self.cache_dictionary_item(state_root_hash_digest, cache_key, Some(bytes.clone()));
        Ok(Some(bytes))
    }

    /// Queries the global state at the current state root hash.
    ///
    /// `Ok(None)` means the node answered that there is no such value; `Err` means the node could
    /// not be asked (transport failure, or still throttled after retries).
    pub(crate) async fn query_global_state_maybe(
        &self,
        key: Key,
        path: Option<String>
    ) -> Result<Option<StoredValue>> {
        let path = match path {
            None => vec![],
            Some(string) => vec![string]
        };
        let state_root_hash = self.get_state_root_hash_digest().await?;
        if let Some(cached) = self.cached_global_state(state_root_hash, &key, &path) {
            return Ok(cached);
        }
        let result = retry_on_rate_limit("query_global_state", || {
            query_global_state(
                self.rpc_id_typed(),
                self.configuration.node_address(),
                self.configuration.verbosity_typed(),
                GlobalStateIdentifier::StateRootHash(state_root_hash),
                key,
                path.clone()
            )
        })
        .await;
        match result {
            Ok(r) => {
                let value = r.result.stored_value;
                self.cache_global_state(state_root_hash, key, path, Some(value.clone()));
                Ok(Some(value))
            }
            // The node answered; a missing value is a legitimate `None` for optional lookups.
            Err(e @ casper_client::Error::ResponseIsRpcError { .. }) if !e.is_rate_limited() => {
                log::debug(format!("query_global_state({key:?}): {e}"));
                self.cache_global_state(state_root_hash, key, path, None);
                Ok(None)
            }
            // Throttled even after retries, or a transport/HTTP failure.
            Err(e) => Err(ClientError(format!(
                "query_global_state({key:?}) failed: {e}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    //! The queries run against a client pinned to a fixed state root hash, with every response
    //! put in its query cache first, so nothing reaches the node. A query the cache cannot answer
    //! goes to `localhost:1` and fails.
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::CasperClient;
    use crate::error::LivenetError;
    use casper_types::account::{Account, AccountHash};
    use casper_types::bytesrepr::{Bytes, ToBytes};
    use casper_types::contract_messages::{Message, MessagePayload, TopicNameHash};
    use casper_types::contracts::{
        ContractHash, ContractPackage, ContractPackageHash, ContractPackageStatus, EntryPoints
    };
    use casper_types::system::auction::{
        BidAddr, BidKind, DelegatorBid, DelegatorKind, ValidatorBid
    };
    use casper_types::{
        AccessRights, CLValue, Contract, ContractWasmHash, Digest, EntityAddr, EntityVersions,
        Groups, Key, NamedKeys, Package, PackageStatus, ProtocolVersion, PublicKey, SecretKey,
        StoredValue, URef, U512
    };
    use odra_core::casper_event_standard::EVENTS_LENGTH;
    use odra_core::consts::{CONTRACT_MAIN_PURSE, EVENTS, RESULT_KEY, STATE_KEY};
    use odra_core::prelude::*;
    use std::collections::BTreeSet;

    const CONTRACT: Address = Address::Contract(ContractPackageHash::new([1; 32]));
    const OLD_VERSION: [u8; 32] = [11; 32];
    const CURRENT_VERSION: [u8; 32] = [12; 32];

    fn pinned() -> Digest {
        Digest::hash(b"pinned")
    }

    fn key(seed: u8) -> SecretKey {
        SecretKey::ed25519_from_bytes([seed; 32]).unwrap()
    }

    fn client() -> CasperClient {
        CasperClient::new(CasperClientConfiguration {
            node_address: "http://localhost:1".to_string(),
            events_url: "http://localhost:1/events".to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![key(1)],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: Some(pinned())
        })
    }

    fn seed(client: &CasperClient, key: Key, path: &[&str], value: Option<StoredValue>) {
        let path = path.iter().map(|s| s.to_string()).collect();
        client.cache_global_state(pinned(), key, path, value);
    }

    fn seed_dictionary(
        client: &CasperClient,
        entity: [u8; 32],
        dictionary: &str,
        item: &str,
        value: Option<Bytes>
    ) {
        let hash_addr = Key::Hash(entity).to_formatted_string();
        let item = (hash_addr, dictionary.to_string(), item.to_string());
        client.cache_dictionary_item(pinned(), item, value);
    }

    /// A legacy contract package with two versions, the newer one current.
    fn legacy_package() -> StoredValue {
        let mut package = ContractPackage::new(
            URef::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            ContractPackageStatus::default()
        );
        package.insert_contract_version(2, ContractHash::new(OLD_VERSION));
        package.insert_contract_version(2, ContractHash::new(CURRENT_VERSION));
        StoredValue::ContractPackage(package)
    }

    /// A Casper 2.0 package with two versions, the newer one current.
    fn package() -> StoredValue {
        let mut package = Package::new(
            EntityVersions::default(),
            BTreeSet::new(),
            Groups::default(),
            PackageStatus::default()
        );
        package.insert_entity_version(2, EntityAddr::SmartContract(OLD_VERSION));
        package.insert_entity_version(2, EntityAddr::SmartContract(CURRENT_VERSION));
        StoredValue::SmartContract(package)
    }

    fn cl_value<T: casper_types::CLTyped + ToBytes>(value: T) -> StoredValue {
        StoredValue::CLValue(CLValue::from_t(value).unwrap())
    }

    fn purse(seed: u8) -> URef {
        URef::new([seed; 32], AccessRights::READ_ADD_WRITE)
    }

    fn assert_client_error<T: core::fmt::Debug>(result: Result<T, LivenetError>, expected: &str) {
        match result {
            Err(LivenetError::ClientError(message)) => {
                assert!(message.contains(expected), "{message}")
            }
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn named_value_is_read_from_the_current_version() {
        for package in [legacy_package(), package()] {
            let client = client();
            seed(&client, CONTRACT.as_key(), &[], Some(package));
            seed(
                &client,
                Key::Hash(CURRENT_VERSION),
                &["total"],
                Some(cl_value(7u32))
            );
            seed(
                &client,
                Key::Hash(CURRENT_VERSION),
                &[],
                Some(cl_value(0u32))
            );
            seed(
                &client,
                Key::Hash(OLD_VERSION),
                &["total"],
                Some(cl_value(1u32))
            );
            seed(&client, CONTRACT.as_key(), &["total"], Some(cl_value(2u32)));
            assert_eq!(
                client.get_named_value(&CONTRACT, "total").unwrap(),
                Some(Bytes::from(7u32.to_bytes().unwrap()))
            );
        }
    }

    #[test]
    fn named_value_that_is_not_a_cl_value_is_an_error() {
        let client = client();
        seed(&client, CONTRACT.as_key(), &[], Some(package()));
        seed(&client, Key::Hash(CURRENT_VERSION), &["missing"], None);
        let account = Account::create(AccountHash::new([5; 32]), NamedKeys::new(), purse(5));
        seed(
            &client,
            Key::Hash(CURRENT_VERSION),
            &["account"],
            Some(StoredValue::Account(account))
        );
        assert_eq!(client.get_named_value(&CONTRACT, "missing").unwrap(), None);
        assert_client_error(
            client.get_named_value(&CONTRACT, "account"),
            "instead of CLValue got"
        );
    }

    #[test]
    fn reading_a_contract_that_is_not_there_is_an_error() {
        let client = client();
        seed(&client, CONTRACT.as_key(), &[], None);
        assert_client_error(
            client.get_named_value(&CONTRACT, "total"),
            "No contract found at"
        );
        seed(&client, Key::Hash([2; 32]), &[], Some(cl_value(1u8)));
        let not_a_package = Address::Contract(ContractPackageHash::new([2; 32]));
        assert_client_error(
            client.native_events_count(&not_a_package),
            "Expected a contract package at"
        );
        assert_client_error(
            client.get_named_value(&not_a_package, "x"),
            "Expected a contract package at"
        );
    }

    #[test]
    fn events_count_is_the_events_length_named_key() {
        let client = client();
        seed(&client, CONTRACT.as_key(), &[], Some(package()));
        seed(
            &client,
            Key::Hash(CURRENT_VERSION),
            &[EVENTS_LENGTH],
            Some(cl_value(3u32))
        );
        assert_eq!(client.events_count(&CONTRACT).unwrap(), Some(3));
        let other = Address::Contract(ContractPackageHash::new([3; 32]));
        seed(&client, other.as_key(), &[], Some(legacy_package()));
        seed(&client, Key::Hash(CURRENT_VERSION), &[EVENTS_LENGTH], None);
        assert_eq!(client.events_count(&other).unwrap(), None);
    }

    #[test]
    fn storage_and_events_are_read_from_the_dictionaries_of_the_current_version() {
        let client = client();
        seed(&client, CONTRACT.as_key(), &[], Some(legacy_package()));
        let bytes = |b: u8| Some(Bytes::from(vec![b]));
        seed_dictionary(&client, CURRENT_VERSION, STATE_KEY, "abc", bytes(1));
        seed_dictionary(&client, CURRENT_VERSION, EVENTS, "abc", bytes(2));
        seed_dictionary(&client, OLD_VERSION, STATE_KEY, "abc", bytes(3));
        seed_dictionary(&client, CURRENT_VERSION, "balances", "abc", bytes(4));
        seed_dictionary(&client, CURRENT_VERSION, EVENTS, "0", bytes(5));
        seed_dictionary(&client, CURRENT_VERSION, EVENTS, "1", bytes(6));
        seed_dictionary(&client, CURRENT_VERSION, EVENTS, "2", None);
        assert_eq!(client.get_value(&CONTRACT, b"abc").unwrap(), bytes(1));
        assert_eq!(
            client
                .get_dictionary_value(&CONTRACT, "balances", b"abc")
                .unwrap(),
            bytes(4)
        );
        assert_eq!(
            client.get_event(&CONTRACT, 0).unwrap(),
            Bytes::from(vec![5])
        );
        assert_eq!(
            client.get_event(&CONTRACT, 1).unwrap(),
            Bytes::from(vec![6])
        );
        assert_client_error(client.get_event(&CONTRACT, 2), "No event at index 2");
    }

    #[test]
    fn dictionary_key_must_be_utf8() {
        let client = client();
        seed(&client, CONTRACT.as_key(), &[], Some(package()));
        // The lossy decoding of these bytes is the replacement character.
        seed_dictionary(
            &client,
            CURRENT_VERSION,
            STATE_KEY,
            "\u{FFFD}",
            Some(Bytes::new())
        );
        assert_client_error(
            client.get_value(&CONTRACT, &[0xff]),
            "Couldn't convert key to string"
        );
    }

    #[test]
    fn only_contract_packages_are_contracts() {
        let client = client();
        // An account is answered without asking the node (nothing is cached for it).
        let account = Address::from(AccountHash::new([5; 32]));
        assert!(!client.has_contract(&account).unwrap());
        let legacy = Address::Contract(ContractPackageHash::new([2; 32]));
        let missing = Address::Contract(ContractPackageHash::new([3; 32]));
        let not_a_package = Address::Contract(ContractPackageHash::new([4; 32]));
        seed(&client, CONTRACT.as_key(), &[], Some(package()));
        seed(&client, legacy.as_key(), &[], Some(legacy_package()));
        seed(&client, missing.as_key(), &[], None);
        seed(&client, not_a_package.as_key(), &[], Some(cl_value(1u8)));
        assert!(client.has_contract(&CONTRACT).unwrap());
        assert!(client.has_contract(&legacy).unwrap());
        assert!(!client.has_contract(&missing).unwrap());
        assert!(!client.has_contract(&not_a_package).unwrap());
    }

    fn main_purse(client: &CasperClient, address: &Address) -> Result<URef, LivenetError> {
        crate::utils::block_on(client.get_main_purse(address))
    }

    #[test]
    fn main_purse_of_an_account() {
        let client = client();
        let account = Address::from(AccountHash::new([5; 32]));
        let value = Account::create(AccountHash::new([5; 32]), NamedKeys::new(), purse(5));
        seed(
            &client,
            account.as_key(),
            &[],
            Some(StoredValue::Account(value))
        );
        assert_eq!(main_purse(&client, &account).unwrap(), purse(5));
        let uref_holder = Address::from(AccountHash::new([6; 32]));
        seed(&client, uref_holder.as_key(), &[], Some(cl_value(purse(6))));
        assert_eq!(main_purse(&client, &uref_holder).unwrap(), purse(6));
        let missing = Address::from(AccountHash::new([7; 32]));
        seed(&client, missing.as_key(), &[], None);
        assert_client_error(main_purse(&client, &missing), "Couldn't get purse uref");
    }

    #[test]
    fn main_purse_of_an_addressable_entity() {
        use casper_types::addressable_entity::{ActionThresholds, AssociatedKeys, EntityKind};
        let client = client();
        let entity = casper_types::AddressableEntity::new(
            casper_types::PackageHash::new([1; 32]),
            casper_types::ByteCodeHash::new([0; 32]),
            ProtocolVersion::V2_0_0,
            purse(7),
            AssociatedKeys::default(),
            ActionThresholds::default(),
            EntityKind::Account(AccountHash::new([7; 32]))
        );
        let account = Address::from(AccountHash::new([7; 32]));
        seed(
            &client,
            account.as_key(),
            &[],
            Some(StoredValue::AddressableEntity(entity))
        );
        assert_eq!(main_purse(&client, &account).unwrap(), purse(7));
    }

    fn legacy_contract(named_keys: NamedKeys) -> StoredValue {
        StoredValue::Contract(Contract::new(
            ContractPackageHash::new([1; 32]),
            ContractWasmHash::new([0; 32]),
            named_keys,
            EntryPoints::new(),
            ProtocolVersion::V2_0_0
        ))
    }

    #[test]
    fn main_purse_of_a_legacy_contract_is_its_named_key() {
        let client = client();
        seed(&client, CONTRACT.as_key(), &[], Some(legacy_package()));
        let mut named_keys = NamedKeys::new();
        named_keys.insert(CONTRACT_MAIN_PURSE.to_string(), Key::URef(purse(8)));
        named_keys.insert("main_purse".to_string(), Key::URef(purse(9)));
        seed(
            &client,
            Key::Hash(CURRENT_VERSION),
            &[],
            Some(legacy_contract(named_keys))
        );
        let mut old_keys = NamedKeys::new();
        old_keys.insert(CONTRACT_MAIN_PURSE.to_string(), Key::URef(purse(10)));
        seed(
            &client,
            Key::Hash(OLD_VERSION),
            &[],
            Some(legacy_contract(old_keys))
        );
        assert_eq!(main_purse(&client, &CONTRACT).unwrap(), purse(8));

        let without_purse = Address::Contract(ContractPackageHash::new([2; 32]));
        let mut package = ContractPackage::new(
            URef::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            ContractPackageStatus::default()
        );
        package.insert_contract_version(2, ContractHash::new([13; 32]));
        seed(
            &client,
            without_purse.as_key(),
            &[],
            Some(StoredValue::ContractPackage(package))
        );
        seed(
            &client,
            Key::Hash([13; 32]),
            &[],
            Some(legacy_contract(NamedKeys::new()))
        );
        assert_client_error(
            main_purse(&client, &without_purse),
            "Contract missing __contract_main_purse named key"
        );

        let not_a_uref = Address::Contract(ContractPackageHash::new([3; 32]));
        let mut package = ContractPackage::new(
            URef::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            ContractPackageStatus::default()
        );
        package.insert_contract_version(2, ContractHash::new([14; 32]));
        seed(
            &client,
            not_a_uref.as_key(),
            &[],
            Some(StoredValue::ContractPackage(package))
        );
        let mut named_keys = NamedKeys::new();
        named_keys.insert(CONTRACT_MAIN_PURSE.to_string(), Key::Hash([15; 32]));
        seed(
            &client,
            Key::Hash([14; 32]),
            &[],
            Some(legacy_contract(named_keys))
        );
        assert_client_error(
            main_purse(&client, &not_a_uref),
            "__contract_main_purse named key is not a URef"
        );

        let current_missing = Address::Contract(ContractPackageHash::new([4; 32]));
        let mut package = ContractPackage::new(
            URef::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            ContractPackageStatus::default()
        );
        package.insert_contract_version(2, ContractHash::new([16; 32]));
        seed(
            &client,
            current_missing.as_key(),
            &[],
            Some(StoredValue::ContractPackage(package))
        );
        seed(&client, Key::Hash([16; 32]), &[], None);
        assert_client_error(
            main_purse(&client, &current_missing),
            "Couldn't get contract for address"
        );
    }

    #[test]
    fn proxy_result_is_read_from_the_caller_account() {
        let mut client = CasperClient::new(CasperClientConfiguration {
            secret_keys: vec![key(1), key(2)],
            ..client().configuration
        });
        client.set_caller(client.get_account(1));
        let result = Bytes::from(vec![1u8, 2, 3]);
        seed(
            &client,
            client.caller().as_key(),
            &[RESULT_KEY],
            Some(cl_value(result.clone()))
        );
        seed(
            &client,
            client.caller().as_key(),
            &[],
            Some(cl_value(Bytes::from(vec![9u8])))
        );
        assert_eq!(crate::utils::block_on(client.get_proxy_result()), result);
    }

    fn message(entity: [u8; 32], payload: u8) -> Message {
        Message::new(
            EntityAddr::SmartContract(entity),
            MessagePayload::Bytes(Bytes::from(vec![payload])),
            "odra_events".to_string(),
            TopicNameHash::new([0x4d; 32]),
            0,
            0
        )
    }

    #[test]
    fn native_events_of_every_version_are_counted_oldest_first() {
        for package in [legacy_package(), package()] {
            let client = client();
            seed(&client, CONTRACT.as_key(), &[], Some(package));
            client.record_messages(vec![
                message(CURRENT_VERSION, 2),
                message(OLD_VERSION, 1),
                message([99; 32], 9),
            ]);
            assert_eq!(client.native_events_count(&CONTRACT).unwrap(), 2);
            assert_eq!(
                client.get_native_event(&CONTRACT, 0).unwrap(),
                Some(Bytes::from(vec![1u8]))
            );
            assert_eq!(
                client.get_native_event(&CONTRACT, 1).unwrap(),
                Some(Bytes::from(vec![2u8]))
            );
            assert_eq!(client.get_native_event(&CONTRACT, 2).unwrap(), None);
        }
    }

    fn validator() -> PublicKey {
        PublicKey::from(&key(40))
    }

    #[test]
    fn validator_info_is_its_validator_bid() {
        let client = client();
        let bid = ValidatorBid::unlocked(validator(), purse(4), U512::from(1_000), 5, 10, 100, 0);
        let bid_key = Key::BidAddr(BidAddr::Validator(validator().to_account_hash()));
        seed(
            &client,
            bid_key,
            &[],
            Some(StoredValue::BidKind(BidKind::Validator(Box::new(
                bid.clone()
            ))))
        );
        assert_eq!(client.get_validator_info(validator()), Some(bid));
        let other = PublicKey::from(&key(41));
        seed(
            &client,
            Key::BidAddr(BidAddr::Validator(other.to_account_hash())),
            &[],
            None
        );
        assert_eq!(client.get_validator_info(other), None);
    }

    #[test]
    fn delegated_amount_is_the_stake_of_the_delegators_purse() {
        let client = client();
        let delegator = Address::from(AccountHash::new([5; 32]));
        let account = Account::create(AccountHash::new([5; 32]), NamedKeys::new(), purse(5));
        seed(
            &client,
            delegator.as_key(),
            &[],
            Some(StoredValue::Account(account))
        );
        let bid_key = Key::BidAddr(BidAddr::DelegatedPurse {
            validator: validator().to_account_hash(),
            delegator: purse(5).addr()
        });
        let bid = DelegatorBid::unlocked(
            DelegatorKind::Purse(purse(5).addr()),
            U512::from(250),
            purse(5),
            validator()
        );
        seed(
            &client,
            bid_key,
            &[],
            Some(StoredValue::BidKind(BidKind::Delegator(Box::new(bid))))
        );
        assert_eq!(
            client.delegated_amount(delegator, validator()),
            U512::from(250)
        );
    }

    #[test]
    fn delegated_amount_is_zero_without_a_bid_or_a_purse() {
        let client = client();
        let delegator = Address::from(AccountHash::new([5; 32]));
        let account = Account::create(AccountHash::new([5; 32]), NamedKeys::new(), purse(5));
        seed(
            &client,
            delegator.as_key(),
            &[],
            Some(StoredValue::Account(account))
        );
        let bid_key = Key::BidAddr(BidAddr::DelegatedPurse {
            validator: validator().to_account_hash(),
            delegator: purse(5).addr()
        });
        seed(&client, bid_key, &[], None);
        assert_eq!(
            client.delegated_amount(delegator, validator()),
            U512::zero()
        );
        let unknown = Address::from(AccountHash::new([6; 32]));
        seed(&client, unknown.as_key(), &[], None);
        assert_eq!(client.delegated_amount(unknown, validator()), U512::zero());
    }
}
