//! Query methods for interacting with Casper node state.

use crate::casper_client::rpc;
use crate::casper_client::Result;
use crate::error::LivenetError::{ClientError, DictQueryError};
use crate::log;
use crate::utils::block_on;
use crate::utils::{extract_stored_value, retry_on_rate_limit, RateLimited};
use casper_client::rpcs::results::{
    GetBalanceResult, GetDeployResult, GetDictionaryItemResult, GetTransactionResult,
    QueryGlobalStateResult
};
use casper_client::rpcs::{AccountIdentifier, DictionaryItemIdentifier, GlobalStateIdentifier};
use casper_types::addressable_entity::NamedKeyAddr;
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

    /// Gets the key stored under a named key of the current version of the contract at
    /// `address`, e.g. the package hash of a factory child, which [Self::get_named_value] can't
    /// read: it follows the key to the package.
    ///
    /// `Ok(None)` means the contract has no such named key; `Err` means the node could not be
    /// asked or `address` holds no contract.
    pub fn get_named_key(&self, address: &Address, name: &str) -> Result<Option<Key>> {
        block_on(self.get_named_key_async(address, name))
    }

    /// Gets the key stored under a named key of a contract, see [Self::get_named_key].
    pub async fn get_named_key_async(&self, address: &Address, name: &str) -> Result<Option<Key>> {
        let entity_addr = self.entity_addr(address).await?;
        match self
            .query_global_state_maybe(Key::Hash(entity_addr.value()), None)
            .await?
        {
            Some(StoredValue::Contract(contract)) => Ok(contract.named_keys().get(name).copied()),
            Some(StoredValue::AddressableEntity(_)) => {
                let named_key = NamedKeyAddr::new_from_string(entity_addr, name.to_string())
                    .map_err(|e| ClientError(format!("Invalid named key {name}: {e:?}")))?;
                match self
                    .query_global_state_maybe(Key::NamedKey(named_key), None)
                    .await?
                {
                    Some(StoredValue::NamedKey(value)) => value.get_key().map(Some).map_err(|e| {
                        ClientError(format!(
                            "Couldn't read named key {name} of {}: {e:?}",
                            address.to_formatted_string()
                        ))
                    }),
                    _ => Ok(None)
                }
            }
            other => Err(ClientError(format!(
                "Expected the contract of {}, found {:?}",
                address.to_formatted_string(),
                other
            )))
        }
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

    /// Returns the balance of an account or a contract.
    ///
    /// A contract that has not moved CSPR yet has no main purse (Odra creates it on first use), so
    /// its balance is zero, as `self_balance` answers on chain.
    pub fn get_balance(&self, address: &Address) -> Result<U512> {
        block_on(self.get_balance_async(address))
    }

    /// Returns the balance of an account or a contract, see [Self::get_balance].
    pub async fn get_balance_async(&self, address: &Address) -> Result<U512> {
        let Some(main_purse) = self.get_main_purse_maybe(address).await? else {
            return Ok(U512::zero());
        };
        let state_root_hash = self.get_state_root_hash_digest().await?;
        let response = retry_on_rate_limit("state_get_balance", || {
            self.rpc_call::<GetBalanceResult>(
                rpc::GET_BALANCE,
                rpc::params::get_balance(state_root_hash, main_purse)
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
    ///
    /// A contract without a main purse yet is an error here; [Self::get_balance] reads it as zero.
    pub async fn get_main_purse(&self, address: &Address) -> Result<URef> {
        self.get_main_purse_maybe(address).await?.ok_or_else(|| {
            ClientError(format!(
                "Contract missing {} named key for address: {:?}",
                CONTRACT_MAIN_PURSE,
                address.to_formatted_string()
            ))
        })
    }

    /// The main purse of an account or a contract; `Ok(None)` for a contract that exists but has
    /// no `__contract_main_purse` yet. An address that does not exist on chain is an error.
    async fn get_main_purse_maybe(&self, address: &Address) -> Result<Option<URef>> {
        let maybe_purse_uref = self
            .query_global_state_maybe(address.as_key(), None)
            .await?;
        let purse_uref_value = maybe_purse_uref.ok_or_else(|| match address {
            // An account is created on chain by the first transfer to it, so a key that was
            // just generated, or one used on another network, has no account yet.
            Address::Account(account_hash) => ClientError(format!(
                "Account {} does not exist on {}: an account exists after it first receives \
                 CSPR (fund it from the faucet or another account)",
                account_hash.to_formatted_string(),
                self.configuration.chain_name()
            )),
            Address::Contract(_) => ClientError(format!(
                "Couldn't get purse uref for address: {:?}",
                address.to_formatted_string()
            ))
        })?;

        match purse_uref_value {
            CLValue(value) => value.into_t().map(Some).map_err(|e| {
                ClientError(format!(
                    "Failed to convert CLValue to URef for address: {:?}, error: {:?}",
                    address.to_formatted_string(),
                    e
                ))
            }),
            StoredValue::AddressableEntity(entity) => Ok(Some(entity.main_purse())),
            StoredValue::Account(account) => Ok(Some(account.main_purse())),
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
                        // Odra creates the purse the first time the contract needs it.
                        let Some(purse_key) = contract.named_keys().get(CONTRACT_MAIN_PURSE) else {
                            return Ok(None);
                        };
                        purse_key.into_uref().map(Some).ok_or_else(|| {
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
        let t = self
            .rpc_call::<GetTransactionResult>(
                rpc::GET_TRANSACTION,
                rpc::params::get_transaction(transaction_hash)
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
        let t = self
            .rpc_call::<GetDeployResult>(rpc::GET_DEPLOY, rpc::params::get_deploy(deploy_hash))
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

    /// Discover the contract address by name: the named key the installation put under the
    /// account the transaction ran as.
    pub(crate) async fn get_contract_address(&self, key_name: &str) -> Result<Address> {
        let account_identifier = match self.account() {
            Some(account) => AccountIdentifier::AccountHash(account),
            None => AccountIdentifier::PublicKey(self.public_key())
        };
        let account_name = self.caller().to_formatted_string();
        let account = self.account_info(account_identifier).await.map_err(|e| {
            ClientError(format!(
                "Couldn't get entity for key: {:?}, reason: {}",
                key_name,
                e.error_message()
            ))
        })?;

        let key = account.named_keys().get(key_name).ok_or_else(|| {
            ClientError(format!(
                "Couldn't get named key {:?} for account: {:?}",
                key_name, account_name
            ))
        })?;

        let package_hash = key.into_package_hash().ok_or_else(|| {
            ClientError(format!(
                "Couldn't get package hash from key {:?} for account: {:?}",
                key_name, account_name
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
        let dictionary_identifier = DictionaryItemIdentifier::new_from_contract_info(
            entity_addr.value(),
            dictionary_name.clone(),
            dictionary_item_key.clone()
        );
        let r = retry_on_rate_limit("state_get_dictionary_item", || {
            self.rpc_call::<GetDictionaryItemResult>(
                rpc::GET_DICTIONARY_ITEM,
                rpc::params::get_dictionary_item(state_root_hash_digest, &dictionary_identifier)
            )
        })
        .await;

        let result = match r {
            Ok(result) => result,
            // The node answered and has no such item: a legitimate miss.
            Err(e @ casper_client::Error::ResponseIsRpcError { .. }) if !e.is_rate_limited() => {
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
            self.rpc_call::<QueryGlobalStateResult>(
                rpc::QUERY_GLOBAL_STATE,
                rpc::params::query_global_state(
                    &GlobalStateIdentifier::StateRootHash(state_root_hash),
                    &key,
                    &path
                )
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
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::CasperClient;
    use casper_types::account::AccountHash;
    use casper_types::contracts::{
        Contract, ContractHash, ContractPackage, ContractPackageHash, EntryPoints, NamedKeys
    };
    use casper_types::ContractWasmHash;
    use casper_types::{AccessRights, Digest, Key, ProtocolVersion, StoredValue, URef, U512};
    use odra_core::consts::CONTRACT_MAIN_PURSE;
    use odra_core::prelude::Address;

    const PACKAGE: [u8; 32] = [5; 32];
    const CONTRACT: [u8; 32] = [6; 32];

    /// A client pinned to one state root hash, so every query is answered from its cache and
    /// nothing goes to the network.
    fn client() -> (CasperClient, Digest) {
        let state_root_hash = Digest::hash(b"state");
        let client = CasperClient::new(CasperClientConfiguration {
            node_address: "http://localhost:1".to_string(),
            events_url: "http://localhost:1/events".to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: Some(state_root_hash),
            account: None,
            signing_transport: Default::default()
        });
        (client, state_root_hash)
    }

    /// Stores an Odra contract (its package and the current version) with `named_keys`.
    fn store_contract(client: &CasperClient, state_root_hash: Digest, named_keys: NamedKeys) {
        let mut package = ContractPackage::default();
        package.insert_contract_version(2, ContractHash::new(CONTRACT));
        let contract = Contract::new(
            ContractPackageHash::new(PACKAGE),
            ContractWasmHash::new([7; 32]),
            named_keys,
            EntryPoints::new(),
            ProtocolVersion::from_parts(2, 0, 0)
        );
        client.cache_global_state(
            state_root_hash,
            Key::Hash(PACKAGE),
            vec![],
            Some(StoredValue::ContractPackage(package))
        );
        client.cache_global_state(
            state_root_hash,
            Key::Hash(CONTRACT),
            vec![],
            Some(StoredValue::Contract(contract))
        );
    }

    fn contract_address() -> Address {
        Address::Contract(casper_types::contracts::ContractPackageHash::new(PACKAGE))
    }

    #[test]
    fn a_contract_without_a_main_purse_has_zero_balance() {
        let (client, state_root_hash) = client();
        store_contract(&client, state_root_hash, NamedKeys::new());

        assert_eq!(
            client.get_balance(&contract_address()).unwrap(),
            U512::zero()
        );
        // Asked for the purse itself, the client still says there is none.
        let error = crate::utils::block_on(client.get_main_purse(&contract_address())).unwrap_err();
        assert!(format!("{error:?}").contains(CONTRACT_MAIN_PURSE));
    }

    #[test]
    fn a_contract_with_a_main_purse_reads_it() {
        let (client, state_root_hash) = client();
        let purse = URef::new([8; 32], AccessRights::READ_ADD_WRITE);
        let mut named_keys = NamedKeys::new();
        named_keys.insert(CONTRACT_MAIN_PURSE.to_string(), Key::URef(purse));
        store_contract(&client, state_root_hash, named_keys);

        assert_eq!(
            crate::utils::block_on(client.get_main_purse(&contract_address())).unwrap(),
            purse
        );
    }

    #[test]
    fn reads_the_key_under_a_named_key() {
        let (client, state_root_hash) = client();
        let child = Key::Hash([9; 32]);
        let mut named_keys = NamedKeys::new();
        named_keys.insert("alice".to_string(), child);
        store_contract(&client, state_root_hash, named_keys);

        assert_eq!(
            client.get_named_key(&contract_address(), "alice").unwrap(),
            Some(child)
        );
        assert_eq!(
            client.get_named_key(&contract_address(), "bob").unwrap(),
            None
        );
    }

    #[test]
    fn an_address_that_does_not_exist_is_still_an_error() {
        let (client, state_root_hash) = client();
        let account = Address::Account(AccountHash::new([9; 32]));
        client.cache_global_state(state_root_hash, account.as_key(), vec![], None);
        client.cache_global_state(state_root_hash, contract_address().as_key(), vec![], None);

        let error = format!("{:?}", client.get_balance(&account).unwrap_err());
        assert!(
            error.contains(&format!(
                "Account account-hash-{} does not exist on casper-net-1",
                "09".repeat(32)
            )),
            "{error}"
        );
        assert!(error.contains("first receives CSPR"), "{error}");
        let error = format!("{:?}", client.get_balance(&contract_address()).unwrap_err());
        assert!(error.contains("Couldn't get purse uref"), "{error}");
    }
}
