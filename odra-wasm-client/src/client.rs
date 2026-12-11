use std::{
    str::FromStr,
    sync::{Arc, Mutex, OnceLock}
};

use crate::{
    cspr_click::{get_account, AccountInfo, CsprClick, SignResult, TransactionResult},
    rpc::{self, Endpoint},
    types::{Address as WasmAddress, IntoWasmValue, PublicKey, Verbosity, U512 as WasmU512}
};
use casper_client::{
    cli::{DeployBuilder, TransactionV1Builder},
    rpcs::{
        results::{
            GetBalanceResult, GetStateRootHashResult, QueryGlobalStateResult, SpeculativeExecResult
        },
        GlobalStateIdentifier
    },
    JsonRpcId
};
use casper_types::{
    bytesrepr::{Bytes, FromBytes, ToBytes},
    contracts::Contract,
    execution::{Effects, TransformKindV2},
    runtime_args, Deploy, Digest, ExecutableDeployItem, Key, PackageHash, PricingMode, RuntimeArgs,
    SecretKey, StoredValue, TimeDiff, Timestamp, Transaction, TransactionRuntimeParams,
    TransferTarget, URef, U512
};
use js_sys::Date;
use odra_core::{
    consts::{CONTRACT_MAIN_PURSE, RESULT_KEY},
    prelude::Address
};
use thiserror::Error;
use wasm_bindgen::prelude::*;

const ARG_PACKAGE_HASH: &str = "package_hash";
const ARG_ENTRY_POINT: &str = "entry_point";
const ARG_ARGS: &str = "args";
const ARG_ATTACHED_VALUE: &str = "attached_value";
const ARG_AMOUNT: &str = "amount";

const DEFAULT_GAS: u64 = 2_500_000_000;
const DEFAULT_TTL: u32 = 5 * 60;
/// The highest gas price a transaction accepts. Casper mainnet and testnet fix the price at 1
/// (`min_gas_price = max_gas_price = 1`), and a node of 2.2.4 rejects a transaction that tolerates
/// more than the network's maximum as having an invalid pricing mode.
const DEFAULT_GAS_TOLERANCE: u8 = 1;
const CHAIN_TESTNET: &str = "casper-test";
const SECRET_KEY_PEM: &str = env!("WASM_CLIENT_SK");

pub const PROXY_CALLER: &[u8; 40824] = include_bytes!("../resources/proxy_caller_with_return.wasm");

static GAS: OnceLock<Arc<Mutex<u64>>> = OnceLock::new();

/// Returns the gas limit for the client for the next calls.
#[wasm_bindgen]
pub fn gas() -> u64 {
    *GAS.get_or_init(|| Arc::new(Mutex::new(DEFAULT_GAS)))
        .lock()
        .unwrap()
}

/// Sets the gas limit for the client for the next calls.
#[wasm_bindgen(js_name = "setGas")]
pub fn set_gas(gas: u64) {
    let g = GAS.get_or_init(|| Arc::new(Mutex::new(DEFAULT_GAS)));
    let mut value = g.lock().unwrap();
    *value = gas;
}

/// Returns the default payment amount for transactions.
#[wasm_bindgen(js_name = "DEFAULT_PAYMENT_AMOUNT")]
pub fn default_payment() -> u64 {
    2_500_000_000
}

/// A client for interacting with the Casper blockchain and CSPR.click.
///
/// The `OdraWasmClient` struct provides methods to interact with the Casper blockchain,
/// including querying balances, transferring tokens, and calling smart contract entry points.
/// It also integrates with CSPR.click for account management and transaction signing.
#[derive(Clone)]
#[wasm_bindgen]
pub struct OdraWasmClient {
    node: Endpoint,
    speculative_node: Endpoint,
    /// Kept for the constructor's signature: `casper-client` printed nothing in wasm either.
    #[allow(dead_code)]
    verbosity: Verbosity,
    chain_name: String,
    ttl: u32
}

#[wasm_bindgen]
impl OdraWasmClient {
    #[wasm_bindgen(constructor)]
    pub fn new(
        node_address: String,
        speculative_node_address: String,
        chain_name: Option<String>,
        ttl: Option<u32>,
        verbosity: Option<Verbosity>
    ) -> Self {
        OdraWasmClient {
            node: Endpoint::new(node_address),
            speculative_node: Endpoint::new(speculative_node_address),
            verbosity: verbosity.unwrap_or(Verbosity::Low),
            chain_name: chain_name.unwrap_or(CHAIN_TESTNET.into()),
            ttl: ttl.unwrap_or(DEFAULT_TTL)
        }
    }

    /// Sets the HTTP headers sent with every request to the node (`nodeAddress`: balances and
    /// the state the client reads), replacing the ones set before; `{}` or `null` removes them.
    /// For CSPR.cloud: `{ Authorization: "<access token>" }`; through CSPR.click's proxy:
    /// `{ Authorization: proxy.RpcDigestToken }`. Contract clients made from this client earlier
    /// send them too. Fails, changing nothing, on a name or value HTTP does not allow.
    #[wasm_bindgen(js_name = "setNodeHeaders")]
    pub fn set_node_headers(&self, headers: JsValue) -> Result<(), JsError> {
        self.node
            .set_headers(headers_from_js(headers)?)
            .map_err(|e| JsError::new(&e))
    }

    /// Sets the HTTP headers sent with every getter call to the speculative execution node
    /// (`speculativeNodeAddress`), as [setNodeHeaders](Self::set_node_headers) does for the node.
    /// Kept apart, so a token for one service is never sent to another.
    #[wasm_bindgen(js_name = "setSpeculativeNodeHeaders")]
    pub fn set_speculative_node_headers(&self, headers: JsValue) -> Result<(), JsError> {
        self.speculative_node
            .set_headers(headers_from_js(headers)?)
            .map_err(|e| JsError::new(&e))
    }

    /// Returns the balance of the specified address.
    #[wasm_bindgen(js_name = "getBalance")]
    pub async fn get_balance_js(&self, address: &WasmAddress) -> Result<WasmU512, JsError> {
        self.get_balance((*address).into()).await.map(Into::into)
    }

    /// Returns the balance of the specified address.
    #[wasm_bindgen(js_name = "caller")]
    pub async fn get_caller(&self) -> Result<WasmAddress, JsError> {
        CsprClick::caller().await
    }

    /// Transfers the specified amount to the given address.
    #[wasm_bindgen(js_name = "transfer")]
    pub async fn transfer(
        &self,
        to: &WasmAddress,
        amount: &WasmU512
    ) -> Result<TransactionResult, JsError> {
        let (caller, public_key) = self.caller_and_public_key()?;
        let transaction: Transaction = self.new_transfer_transaction(caller, **to, **amount)?;
        CsprClick::send_transaction(transaction, public_key).await
    }

    /// Call the connect() method using a provider name as the first parameter to request a connection using that wallet
    /// or login mechanism.
    ///
    /// Some providers may need an options argument to indicate the connection behavior requested.
    #[wasm_bindgen(js_name = "connect")]
    pub async fn connect(&self, provider: &str) -> Result<AccountInfo, JsError> {
        CsprClick::connect(provider).await
    }

    /// Triggers a request to a UI library to show a sign-in dialog.
    #[wasm_bindgen(js_name = "signIn")]
    pub async fn sign_in(&self) -> Result<(), JsError> {
        CsprClick::sign_in().await
    }

    /// Closes an active session in your dApp.
    ///
    /// Triggers the [Event::SignedOut](crate::cspr_click::event::Event::SignedOut) event.
    #[wasm_bindgen(js_name = "signOut")]
    pub async fn sign_out(&self) -> Result<(), JsError> {
        CsprClick::sign_out().await
    }

    /// Usually you will call signOut() method to close a user session. Use disconnect() when you want to clear
    /// the connection between the wallet and your app. Next time the user signs in with that wallet, he'll
    /// must grant connection permission again.
    #[wasm_bindgen(js_name = "disconnect")]
    pub async fn disconnect_from_site(&self) -> Result<bool, JsError> {
        CsprClick::disconnect().await
    }

    /// Starts a session with the indicated account. This account must be one of the accounts returned
    /// in getKnownAccounts or getSignInOptions.
    ///
    /// Note that no interaction with the account provider is required to sign-in. CSPR.click will check and restore
    /// the connection if needed when there's a transaction or message to sign.
    #[wasm_bindgen(js_name = "signInWithAccount")]
    pub async fn sign_in_with_account(
        &self,
        account: &AccountInfo
    ) -> Result<AccountInfo, JsError> {
        CsprClick::sign_in_with_account(account.clone()).await
    }

    /// Returns true if the provider is unlocked. false if the provider is locked.
    #[wasm_bindgen(js_name = "isUnlocked")]
    pub async fn is_unlocked(&self, provider: &str) -> Result<bool, JsError> {
        CsprClick::is_unlocked(provider).await
    }

    /// Gets the public key for the current session (if any).
    #[wasm_bindgen(js_name = "getActivePublicKey")]
    pub async fn get_active_public_key(&self) -> Result<String, JsError> {
        CsprClick::get_active_public_key().await
    }

    /// Gets the account for the current session (if any).
    #[wasm_bindgen(js_name = "getActiveAccount")]
    pub async fn get_active_account(&self) -> Result<AccountInfo, JsError> {
        CsprClick::get_active_account().await
    }

    /// Call this method to request CSPR.click UI to show the Switch Account modal window.
    #[wasm_bindgen(js_name = "switchAccount")]
    pub async fn request_switch_account(&self) -> Result<(), JsError> {
        CsprClick::switch_account().await
    }

    /// Triggers the mechanisms to request your user to sign a text message with the active wallet.
    #[wasm_bindgen(js_name = "signMessage")]
    pub async fn sign_message(&self, message: String) -> Result<SignResult, JsError> {
        CsprClick::sign_message(&message).await
    }
}

impl OdraWasmClient {
    fn rpc_id(&self) -> JsonRpcId {
        JsonRpcId::String("1".to_string())
    }

    fn pricing_mode(&self) -> PricingMode {
        PricingMode::PaymentLimited {
            payment_amount: gas(),
            gas_price_tolerance: DEFAULT_GAS_TOLERANCE,
            standard_payment: true
        }
    }

    fn caller_and_public_key(&self) -> Result<(Address, String), JsError> {
        let public_key = get_account()?.public_key;
        let caller = PublicKey::new(&public_key)
            .map_err(|e| JsError::new(&e.to_string()))
            .map(Into::<WasmAddress>::into)?
            .into();
        Ok((caller, public_key))
    }
}

impl OdraWasmClient {
    pub async fn call_entry_point(
        &self,
        contract_address: Address,
        entry_point: &str,
        runtime_args: RuntimeArgs
    ) -> Result<TransactionResult, JsError> {
        let (caller, public_key) = self.caller_and_public_key()?;
        let transaction =
            self.new_call_transaction(caller, contract_address, entry_point, runtime_args)?;
        CsprClick::send_transaction(transaction, public_key).await
    }

    #[allow(deprecated)]
    pub async fn call_entry_point_with_proxy<R, T: FromBytes + IntoWasmValue<R>>(
        &self,
        address: Address,
        entry_point: &str,
        runtime_args: RuntimeArgs
    ) -> Result<R, JsError> {
        let hash = address
            .as_contract_package_hash()
            .ok_or(ClientError::InvalidContractAddress(address))?;
        let args_bytes: Vec<u8> = runtime_args.to_bytes()?;
        let args = runtime_args! {
            ARG_PACKAGE_HASH => hash,
            ARG_ENTRY_POINT => entry_point,
            ARG_ARGS => Bytes::from(args_bytes),
            ARG_ATTACHED_VALUE => U512::zero(),
            ARG_AMOUNT => U512::zero(),
        };

        let sk = secret_key()?;
        let signed_deploy = self.new_proxy_deploy(&sk, args).await?;
        let result = self
            .speculative_node
            .call::<SpeculativeExecResult>(
                self.rpc_id(),
                rpc::SPECULATIVE_EXEC,
                rpc::params::speculative_exec(&signed_deploy)
            )
            .await?
            .result
            .execution_result;

        if let Some(ref error) = result.error {
            return Err(JsError::new(&format!(
                "Speculative execution failed for '{}': {}",
                entry_point, error
            )));
        }

        let bytes = find_result(&result.effects)?;
        let (result, _) = T::from_bytes(&bytes)?;
        Ok(result.to_wasm_value())
    }

    pub async fn call_payable_entry_point(
        &self,
        contract_address: Address,
        entry_point: &str,
        runtime_args: RuntimeArgs,
        attached_value: U512
    ) -> Result<TransactionResult, JsError> {
        let (caller, public_key) = self.caller_and_public_key()?;
        let hash = contract_address
            .as_contract_package_hash()
            .ok_or(ClientError::InvalidContractAddress(contract_address))?;
        let args_bytes: Vec<u8> = runtime_args.to_bytes()?;
        let args = runtime_args! {
            ARG_PACKAGE_HASH => hash,
            ARG_ENTRY_POINT => entry_point,
            ARG_ARGS => Bytes::from(args_bytes),
            ARG_ATTACHED_VALUE => attached_value,
            ARG_AMOUNT => attached_value,
        };
        let transaction = self.new_proxy_transaction(caller, args)?;
        CsprClick::send_transaction(transaction, public_key).await
    }
}

impl OdraWasmClient {
    async fn get_state_root_hash(&self) -> Result<Digest, JsError> {
        self.node
            .call::<GetStateRootHashResult>(self.rpc_id(), rpc::GET_STATE_ROOT_HASH, None)
            .await?
            .result
            .state_root_hash
            .ok_or(JsError::new("State root hash is None"))
    }

    async fn query_global_state(
        &self,
        key: Key,
        path: Option<String>
    ) -> Result<StoredValue, JsError> {
        let path = match path {
            None => vec![],
            Some(string) => vec![string]
        };
        let digest = self.get_state_root_hash().await?;
        Ok(self
            .node
            .call::<QueryGlobalStateResult>(
                self.rpc_id(),
                rpc::QUERY_GLOBAL_STATE,
                rpc::params::query_global_state(
                    &GlobalStateIdentifier::StateRootHash(digest),
                    &key,
                    &path
                )
            )
            .await?
            .result
            .stored_value)
    }

    /// Gets an uref for a main purse of an account or a contract; `None` for a contract that
    /// has no main purse yet.
    async fn get_main_purse(&self, address: &Address) -> Result<Option<URef>, JsError> {
        let purse_uref_value = self.query_global_state(address.as_key(), None).await?;

        let result = match purse_uref_value {
            StoredValue::CLValue(value) => value.into_t().map(Some).map_err(|_| {
                ClientError::ReadGlobalStateError(format!(
                    "Couldn't get CLValue for address: {:?}",
                    address.to_formatted_string()
                ))
            }),
            StoredValue::AddressableEntity(entity) => Ok(Some(entity.main_purse())),
            StoredValue::Account(account) => Ok(Some(account.main_purse())),
            StoredValue::ContractPackage(contract_package) => {
                let last_version = contract_package.current_contract_hash().ok_or(
                    ClientError::ReadGlobalStateError(format!(
                        "Couldn't get last version for address: {:?}",
                        address.to_formatted_string()
                    ))
                )?;
                let maybe_contract = self
                    .query_global_state(Key::Hash(last_version.value()), None)
                    .await?;
                match maybe_contract {
                    StoredValue::Contract(contract) => contract_main_purse(&contract, address),
                    _ => Err(ClientError::ReadGlobalStateError(format!(
                        "Couldn't get main purse for address: {:?}",
                        address.to_formatted_string()
                    )))
                }
            }
            _ => Err(ClientError::ReadGlobalStateError(format!(
                "Getting main purse is not supported for: {:?}",
                purse_uref_value
            )))
        }?;
        Ok(result)
    }

    /// The balance of an account or a contract; zero for a contract without a main purse yet,
    /// as `self_balance` answers on chain.
    async fn get_balance(&self, address: Address) -> Result<U512, JsError> {
        let Some(purse) = self.get_main_purse(&address).await? else {
            return Ok(U512::zero());
        };
        let state_root_hash = self.get_state_root_hash().await?;

        let result = self
            .node
            .call::<GetBalanceResult>(
                self.rpc_id(),
                rpc::GET_BALANCE,
                rpc::params::get_balance(state_root_hash, purse)
            )
            .await?;

        Ok(result.result.balance_value)
    }

    fn new_call_transaction(
        &self,
        caller: Address,
        contract_address: Address,
        entry_point: &str,
        runtime_args: RuntimeArgs
    ) -> Result<Transaction, JsError> {
        let transaction_builder = TransactionV1Builder::new_targeting_package(
            package_hash(contract_address)?,
            None,
            entry_point,
            TransactionRuntimeParams::VmCasperV1
        );
        Ok(Transaction::V1(
            transaction_builder
                .with_initiator_addr(
                    *caller
                        .as_account_hash()
                        .ok_or(ClientError::InvalidAccountAddress(caller))?
                )
                .with_ttl(TimeDiff::from_seconds(self.ttl))
                .with_chain_name(&self.chain_name)
                .with_pricing_mode(self.pricing_mode())
                .with_timestamp(now()?)
                .with_runtime_args(runtime_args)
                .build()?
        ))
    }

    async fn new_proxy_deploy(&self, sk: &SecretKey, args: RuntimeArgs) -> Result<Deploy, JsError> {
        let proxy_bytes = PROXY_CALLER.to_vec().into();
        Ok(DeployBuilder::new(
            &self.chain_name,
            ExecutableDeployItem::ModuleBytes {
                module_bytes: proxy_bytes,
                args
            }
        )
        .with_ttl(TimeDiff::from_seconds(self.ttl))
        .with_account(sk.into())
        .with_timestamp(now()?)
        .with_payment(ExecutableDeployItem::ModuleBytes {
            module_bytes: Default::default(),
            args: runtime_args! {
                "amount" => U512::from(gas())
            }
        })
        .with_secret_key(sk)
        .build()?)
    }

    fn new_transfer_transaction(
        &self,
        caller: Address,
        to: Address,
        amount: U512
    ) -> Result<Transaction, JsError> {
        let transaction_builder = TransactionV1Builder::new_transfer(
            amount,
            None,
            TransferTarget::AccountHash(
                *to.as_account_hash()
                    .ok_or(ClientError::InvalidAccountAddress(to))?
            ),
            None
        )
        .map_err(ClientError::CLValue)?;

        Ok(Transaction::V1(
            transaction_builder
                .with_initiator_addr(
                    *caller
                        .as_account_hash()
                        .ok_or(ClientError::InvalidAccountAddress(caller))?
                )
                .with_ttl(TimeDiff::from_seconds(self.ttl))
                .with_chain_name(&self.chain_name)
                .with_pricing_mode(self.pricing_mode())
                .with_timestamp(now()?)
                .build()?
        ))
    }

    fn new_proxy_transaction(
        &self,
        caller: Address,
        args: RuntimeArgs
    ) -> Result<Transaction, JsError> {
        let proxy_bytes = PROXY_CALLER.to_vec().into();
        let transaction_builder = TransactionV1Builder::new_session(
            true,
            proxy_bytes,
            TransactionRuntimeParams::VmCasperV1
        );
        Ok(Transaction::V1(
            transaction_builder
                .with_initiator_addr(
                    *caller
                        .as_account_hash()
                        .ok_or(ClientError::InvalidAccountAddress(caller))?
                )
                .with_runtime_args(args)
                .with_ttl(TimeDiff::from_seconds(self.ttl))
                .with_chain_name(&self.chain_name)
                .with_pricing_mode(self.pricing_mode())
                .with_timestamp(now()?)
                .build()?
        ))
    }
}

/// Finds the value a proxy call returned.
///
/// The proxy caller stores the result of the call in a new URef and puts that URef under the
/// [RESULT_KEY] named key of the calling account. A call may write other values before that - a
/// getter that reads a dictionary for the first time creates it - so the result is the value
/// written under that URef, not the first value written.
fn find_result(effects: &Effects) -> Result<Bytes, ClientError> {
    let transforms = effects.transforms();
    let result_uref = transforms
        .iter()
        .find_map(|transform| match transform.kind() {
            TransformKindV2::AddKeys(named_keys) => {
                named_keys.get(RESULT_KEY).and_then(|key| key.as_uref())
            }
            _ => None
        })
        .ok_or(ClientError::ResultNotFound)?;
    transforms
        .iter()
        .rev()
        .find_map(|transform| match (transform.key(), transform.kind()) {
            (Key::URef(uref), TransformKindV2::Write(StoredValue::CLValue(cl_value)))
                if uref.addr() == result_uref.addr() =>
            {
                Some(cl_value.clone())
            }
            _ => None
        })
        .ok_or(ClientError::ResultNotFound)?
        .into_t::<Bytes>()
        .map_err(ClientError::CLValue)
}

/// The package a call transaction targets: only a contract package hash can be called.
fn package_hash(contract_address: Address) -> Result<PackageHash, ClientError> {
    contract_address
        .as_package_hash()
        .ok_or(ClientError::InvalidContractAddress(contract_address))
}

fn now() -> Result<Timestamp, JsError> {
    let now = Date::new_0();
    let now_str = now
        .to_iso_string()
        .as_string()
        .ok_or_else(|| JsError::new("Failed to convert date to string"))?;
    let timestamp = Timestamp::from_str(&now_str)?;
    Ok(timestamp)
}

#[derive(Error, Debug)]
pub enum ClientError {
    #[error("Invalid account address: {:?}", .0.to_formatted_string())]
    InvalidAccountAddress(Address),
    #[error("Address is not a contract package hash: {:?}", .0.to_formatted_string())]
    InvalidContractAddress(Address),
    #[error("Failed to serialize/deserialize CLValue: {0}")]
    CLValue(casper_types::CLValueError),
    #[error("Read global state error: {0}")]
    ReadGlobalStateError(String),
    #[error("The call returned no result")]
    ResultNotFound,
    #[error("WASM_CLIENT_SK was empty at build time")]
    MissingSecretKey,
    #[error("Invalid secret key: {0}")]
    InvalidSecretKey(String)
}

/// Reads the secret key baked in at build time from the `WASM_CLIENT_SK` environment variable.
fn secret_key() -> Result<SecretKey, ClientError> {
    if SECRET_KEY_PEM.is_empty() {
        return Err(ClientError::MissingSecretKey);
    }
    SecretKey::from_pem(SECRET_KEY_PEM).map_err(|e| ClientError::InvalidSecretKey(e.to_string()))
}

/// The main purse of an Odra contract. Odra creates `__contract_main_purse` the first time the
/// contract needs a purse (a payable call, a transfer, `self_balance` in a transaction), so a
/// contract that has not moved CSPR yet has none: `Ok(None)`.
fn contract_main_purse(
    contract: &Contract,
    address: &Address
) -> Result<Option<URef>, ClientError> {
    match contract.named_keys().get(CONTRACT_MAIN_PURSE) {
        None => Ok(None),
        Some(key) => key.into_uref().map(Some).ok_or_else(|| {
            ClientError::ReadGlobalStateError(format!(
                "{CONTRACT_MAIN_PURSE} named key is not a URef for address: {:?}",
                address.to_formatted_string()
            ))
        })
    }
}

/// The headers given to `setNodeHeaders`/`setSpeculativeNodeHeaders`: an object of strings, or
/// `null`/`undefined` for none.
fn headers_from_js(
    headers: JsValue
) -> Result<std::collections::BTreeMap<String, String>, JsError> {
    use gloo_utils::format::JsValueSerdeExt;
    if headers.is_null() || headers.is_undefined() {
        return Ok(Default::default());
    }
    headers.into_serde().map_err(|_| {
        JsError::new("headers must be an object of strings, e.g. { Authorization: token }")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use casper_types::{contracts::NamedKeys, execution::TransformV2, AccessRights, CLValue, URef};

    const RESULT_UREF: URef = URef::new([7; 32], AccessRights::READ_ADD_WRITE);

    fn write(uref: URef, value: CLValue) -> TransformV2 {
        TransformV2::new(
            Key::URef(uref.remove_access_rights()),
            TransformKindV2::Write(StoredValue::CLValue(value))
        )
    }

    fn add_key(name: &str, uref: URef) -> TransformV2 {
        let mut named_keys = NamedKeys::new();
        named_keys.insert(name.to_string(), Key::URef(uref));
        TransformV2::new(Key::Hash([1; 32]), TransformKindV2::AddKeys(named_keys))
    }

    fn result_value(bytes: Vec<u8>) -> CLValue {
        CLValue::from_t(Bytes::from(bytes)).unwrap()
    }

    fn effects(transforms: Vec<TransformV2>) -> Effects {
        let mut effects = Effects::new();
        for transform in transforms {
            effects.push(transform);
        }
        effects
    }

    /// `build.rs` passes the key of `WASM_CLIENT_SK` on one line.
    #[test]
    fn a_pem_on_one_line_is_a_valid_key() {
        let pem = SecretKey::generate_ed25519().unwrap().to_pem().unwrap();
        assert!(pem.trim().contains('\n'));
        assert!(SecretKey::from_pem(pem.replace(['\r', '\n'], "")).is_ok());
    }

    #[test]
    fn finds_the_result() {
        let effects = effects(vec![
            write(RESULT_UREF, result_value(vec![1, 2, 3])),
            add_key(RESULT_KEY, RESULT_UREF),
        ]);
        assert_eq!(find_result(&effects).unwrap(), Bytes::from(vec![1, 2, 3]));
    }

    /// A getter that reads a dictionary nobody has written to creates it: a unit value written
    /// under a new URef, before the result.
    #[test]
    fn skips_values_written_before_the_result() {
        let dictionary = URef::new([3; 32], AccessRights::READ_ADD_WRITE);
        let effects = effects(vec![
            write(dictionary, CLValue::unit()),
            add_key("owners", dictionary),
            write(RESULT_UREF, result_value(vec![0])),
            add_key(RESULT_KEY, RESULT_UREF),
        ]);
        assert_eq!(find_result(&effects).unwrap(), Bytes::from(vec![0]));
    }

    #[test]
    fn reports_a_missing_result() {
        let dictionary = URef::new([3; 32], AccessRights::READ_ADD_WRITE);
        let effects = effects(vec![
            write(dictionary, CLValue::unit()),
            add_key("owners", dictionary),
        ]);
        assert!(matches!(
            find_result(&effects),
            Err(ClientError::ResultNotFound)
        ));
    }

    #[test]
    fn a_call_targets_the_package_of_a_contract() {
        let contract =
            Address::Contract(casper_types::contracts::ContractPackageHash::new([2; 32]));
        assert_eq!(package_hash(contract).unwrap(), PackageHash::new([2; 32]));
    }

    /// An account is not a contract: `InvalidContractAddress`, not `InvalidAccountAddress` (#814).
    #[test]
    fn a_call_to_an_account_is_an_invalid_contract_address() {
        let account = Address::Account(casper_types::account::AccountHash::new([1; 32]));
        let err = package_hash(account).unwrap_err();
        assert!(
            matches!(err, ClientError::InvalidContractAddress(address) if address == account),
            "{err:?}"
        );
        assert_eq!(
            err.to_string(),
            format!(
                "Address is not a contract package hash: {:?}",
                account.to_formatted_string()
            )
        );
    }
    fn contract_with(named_keys: NamedKeys) -> Contract {
        Contract::new(
            casper_types::contracts::ContractPackageHash::new([5; 32]),
            casper_types::ContractWasmHash::new([6; 32]),
            named_keys,
            casper_types::contracts::EntryPoints::new(),
            casper_types::ProtocolVersion::from_parts(2, 0, 0)
        )
    }

    /// A contract that has not moved CSPR yet has no purse: its balance is zero, not an error.
    #[test]
    fn a_contract_without_a_main_purse_has_none() {
        let address = Address::Contract(casper_types::contracts::ContractPackageHash::new([5; 32]));
        let contract = contract_with(NamedKeys::new());
        assert!(matches!(contract_main_purse(&contract, &address), Ok(None)));

        let purse = URef::new([8; 32], AccessRights::READ_ADD_WRITE);
        let mut named_keys = NamedKeys::new();
        named_keys.insert(CONTRACT_MAIN_PURSE.to_string(), Key::URef(purse));
        let contract = contract_with(named_keys);
        assert!(matches!(contract_main_purse(&contract, &address), Ok(Some(p)) if p == purse));

        let mut named_keys = NamedKeys::new();
        named_keys.insert(CONTRACT_MAIN_PURSE.to_string(), Key::Hash([9; 32]));
        let contract = contract_with(named_keys);
        assert!(contract_main_purse(&contract, &address).is_err());
    }
}
