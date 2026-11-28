//! Transaction building and deployment methods.

use crate::casper_client::transaction_watcher::ProcessedTransaction;
use crate::casper_client::Result;
use crate::error::LivenetError;
use crate::log;
use crate::utils::block_on;
use casper_client::cli::TransactionV1Builder;
use casper_client::put_transaction;
use casper_types::bytesrepr::{Bytes, ToBytes};
use casper_types::execution::ExecutionResultV1::{Failure, Success};
use casper_types::{
    execution::ExecutionResult, runtime_args, PricingMode, RuntimeArgs, Timestamp, Transaction,
    TransactionHash, TransactionRuntimeParams, TransferTarget, U512
};
use odra_core::consts::{
    AMOUNT_ARG, ARGS_ARG, ATTACHED_VALUE_ARG, ENTRY_POINT_ARG, PACKAGE_HASH_ARG,
    PACKAGE_HASH_KEY_NAME_ARG
};
use odra_core::prelude::*;
use odra_core::{CallDef, DeployReport};

/// Gas amount used for native transfers.
const NATIVE_TRANSFER_GAS: u64 = 100_000_000u64;

/// Transaction methods implementation for CasperClient.
impl super::CasperClient {
    /// Transfers the specified number of tokens to the given address.
    pub fn transfer(
        &self,
        to: Address,
        amount: U512,
        timestamp: Timestamp
    ) -> Result<TransactionHash> {
        block_on(self.transfer_async(to, amount, timestamp))
    }

    /// Transfers the specified number of tokens to the given address.
    pub async fn transfer_async(
        &self,
        to: Address,
        amount: U512,
        timestamp: Timestamp
    ) -> Result<TransactionHash> {
        let transaction = self.new_transfer_transaction(to, amount, timestamp)?;
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        self.put_transaction(transaction, GasEntry::Transfer).await
    }

    /// Deploy the contract.
    pub fn deploy_wasm(
        &self,
        contract_name: &str,
        args: RuntimeArgs,
        timestamp: Timestamp,
        wasm_bytes: Vec<u8>
    ) -> Result<Address> {
        block_on(self.deploy_wasm_async(contract_name, args, timestamp, wasm_bytes))
    }

    /// Deploy the contract.
    pub async fn deploy_wasm_async(
        &self,
        contract_name: &str,
        args: RuntimeArgs,
        timestamp: Timestamp,
        wasm_bytes: Vec<u8>
    ) -> Result<Address> {
        log::info(format!("Deploying \"{}\".", contract_name));

        let package_hash_key_name: String = args
            .get(PACKAGE_HASH_KEY_NAME_ARG)
            .ok_or_else(|| {
                LivenetError::ExecutionError(format!(
                    "Missing required argument: {}",
                    PACKAGE_HASH_KEY_NAME_ARG
                ))
            })?
            .clone()
            .into_t()
            .map_err(|e| {
                LivenetError::ExecutionError(format!(
                    "Failed to parse {} argument: {:?}",
                    PACKAGE_HASH_KEY_NAME_ARG, e
                ))
            })?;

        if self.gas.is_zero() {
            return Err(LivenetError::GasNotSet);
        }

        let transaction =
            self.new_wasm_deploy_transaction(Bytes::from(wasm_bytes), args, timestamp)?;
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        let entry = GasEntry::WasmDeploy(format!("{}.wasm", contract_name));
        self.put_transaction(transaction, entry).await?;

        let address = self.get_contract_address(&package_hash_key_name).await?;
        log::info(format!(
            "Contract {:?} deployed.",
            &address.to_formatted_string()
        ));

        Ok(address)
    }

    /// Deploy the entrypoint call using getter_proxy.
    /// It runs the getter_proxy contract in an account context and stores the return value of the call
    /// in under the key RESULT_KEY.
    pub fn deploy_entrypoint_call_with_proxy(
        &self,
        address: Address,
        call_def: CallDef,
        timestamp: Timestamp
    ) -> Result<Bytes> {
        block_on(self.deploy_entrypoint_call_with_proxy_async(address, call_def, timestamp))
    }

    /// Deploy the entrypoint call using getter_proxy.
    /// It runs the getter_proxy contract in an account context and stores the return value of the call
    /// in under the key RESULT_KEY.
    pub async fn deploy_entrypoint_call_with_proxy_async(
        &self,
        address: Address,
        call_def: CallDef,
        timestamp: Timestamp
    ) -> Result<Bytes> {
        log::info(format!(
            "Calling {:?} with entrypoint \"{}\" through proxy.",
            address.to_formatted_string(),
            call_def.entry_point()
        ));

        let hash = address.as_contract_package_hash().ok_or_else(|| {
            LivenetError::ExecutionError(format!(
                "Address {:?} is not a contract package hash. Expected contract address.",
                address.to_formatted_string()
            ))
        })?;
        let args_bytes: Vec<u8> = call_def
            .args()
            .to_bytes()
            .expect("Should serialize to bytes");
        let entry_point = call_def.entry_point();
        let entry = GasEntry::ContractCall(address, call_def.clone());
        let args = runtime_args! {
            PACKAGE_HASH_ARG => hash,
            ENTRY_POINT_ARG => entry_point,
            ARGS_ARG => Bytes::from(args_bytes),
            ATTACHED_VALUE_ARG => call_def.amount(),
            AMOUNT_ARG => call_def.amount(),
        };

        let module_bytes = include_bytes!("../../resources/proxy_caller_with_return.wasm")
            .to_vec()
            .into();

        let transaction = self.new_wasm_deploy_transaction(module_bytes, args, timestamp)?;
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        self.ensure_not_pinned()?;
        let watch = self.watcher.start_watching().await?;

        let response = put_transaction(
            self.rpc_id_typed(),
            self.configuration.node_address(),
            self.configuration.verbosity_typed(),
            transaction
        )
        .await
        .map_err(put_transaction_error)?;
        let transaction_hash = response.result.transaction_hash;
        let result = watch.wait_for_transaction_hash(&transaction_hash).await?;
        self.process_transaction(result, transaction_hash, entry)?;
        Ok(self.get_proxy_result().await)
    }

    /// Deploy the entrypoint call.
    pub fn deploy_entrypoint_call(
        &self,
        addr: Address,
        call_def: CallDef,
        timestamp: Timestamp
    ) -> Result<Bytes> {
        block_on(self.deploy_entrypoint_call_async(addr, call_def, timestamp))
    }

    /// Deploy the entrypoint call.
    pub async fn deploy_entrypoint_call_async(
        &self,
        addr: Address,
        call_def: CallDef,
        timestamp: Timestamp
    ) -> Result<Bytes> {
        log::info(format!(
            "Calling {:?} directly with entrypoint \"{}\".",
            addr.to_formatted_string(),
            call_def.entry_point()
        ));

        let entry = GasEntry::ContractCall(addr, call_def.clone());
        let transaction = self.new_call_transaction(addr, call_def, timestamp)?;
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        self.ensure_not_pinned()?;
        let watch = self.watcher.start_watching().await?;

        let response = put_transaction(
            self.rpc_id_typed(),
            self.configuration.node_address(),
            self.configuration.verbosity_typed(),
            transaction
        )
        .await;
        let transaction_hash = response
            .map_err(put_transaction_error)?
            .result
            .transaction_hash;
        let result = watch.wait_for_transaction_hash(&transaction_hash).await?;
        self.process_transaction(result, transaction_hash, entry)
            .map(|_| ().to_bytes().expect("Couldn't serialize (). This shouldn't happen.").into())
    }

    async fn put_transaction(
        &self,
        transaction: Transaction,
        entry: GasEntry
    ) -> Result<TransactionHash> {
        log::debug("[TX] Starting event watcher before sending transaction...");
        self.ensure_not_pinned()?;
        let watch = self.watcher.start_watching().await?;
        log::debug("[TX] Event watcher ready, now sending transaction...");

        let response = put_transaction(
            self.rpc_id_typed(),
            self.configuration.node_address(),
            self.configuration.verbosity_typed(),
            transaction
        )
        .await
        .map_err(put_transaction_error)?;
        let transaction_hash = response.result.transaction_hash;
        log::debug(format!(
            "[TX] Transaction sent with hash: {}",
            transaction_hash.to_hex_string()
        ));
        let result = watch.wait_for_transaction_hash(&transaction_hash).await?;
        self.process_transaction(result, transaction_hash, entry)?;
        Ok(transaction_hash)
    }

    /// Handles the result of an executed transaction: records its messages and gas (a failed
    /// transaction consumed gas too) and turns a failure into an error.
    fn process_transaction(
        &self,
        processed: ProcessedTransaction,
        transaction_hash: TransactionHash,
        entry: GasEntry
    ) -> Result<()> {
        // The transaction changed the global state; the next query must see the new root.
        self.invalidate_state_root_hash();
        self.record_messages(processed.messages);
        let gas = consumed_gas(&processed.execution_result);
        self.record_gas(gas, entry.into_report(gas));
        let deploy_hash_str = transaction_hash.to_hex_string();
        match processed.execution_result {
            ExecutionResult::V1(r) => match r {
                Failure { error_message, .. } => {
                    log::error(format!(
                        "Deploy V1 {:?} failed with error: {:?}.",
                        deploy_hash_str, error_message
                    ));
                    Err(LivenetError::ExecutionError(error_message.to_string()))
                }
                Success { .. } => {
                    log::info(format!(
                        "Deploy {:?} successfully executed.",
                        deploy_hash_str
                    ));
                    Ok(())
                }
            },
            ExecutionResult::V2(r) => match r.error_message {
                None => {
                    log::info(format!(
                        "Transaction {:?} successfully executed.",
                        &deploy_hash_str,
                    ));
                    if let Some(url) = self.configuration.transaction_url(&deploy_hash_str) {
                        log::link(url);
                    }
                    Ok(())
                }
                Some(error_message) => {
                    log::error(format!(
                        "Transaction {:?} failed with error: {:?}.",
                        deploy_hash_str, error_message,
                    ));
                    if let Some(url) = self.configuration.transaction_url(&deploy_hash_str) {
                        log::link(url);
                    }
                    Err(LivenetError::ExecutionError(error_message.to_string()))
                }
            }
        }
    }

    fn new_wasm_deploy_transaction(
        &self,
        transaction_bytes: Bytes,
        args: RuntimeArgs,
        timestamp: Timestamp
    ) -> Result<Transaction> {
        let transaction_builder = TransactionV1Builder::new_session(
            true,
            transaction_bytes,
            TransactionRuntimeParams::VmCasperV1
        );
        Ok(Transaction::V1(
            transaction_builder
                .with_runtime_args(args)
                .with_ttl(self.configuration.ttl())
                .with_chain_name(self.configuration.chain_name())
                .with_pricing_mode(self.pricing_mode())
                .with_secret_key(self.secret_key())
                .with_timestamp(timestamp)
                .build()
                .map_err(|_| LivenetError::InvalidTransaction)?
        ))
    }

    fn new_transfer_transaction(
        &self,
        to: Address,
        amount: U512,
        timestamp: Timestamp
    ) -> Result<Transaction> {
        let target = TransferTarget::AccountHash(
            *to.as_account_hash()
                .ok_or(LivenetError::InvalidTransferTarget(to))?
        );
        let transaction_builder = TransactionV1Builder::new_transfer(amount, None, target, None)
            .map_err(|_| LivenetError::SerializationError)?;
        Ok(Transaction::V1(
            transaction_builder
                .with_ttl(self.configuration.ttl())
                .with_chain_name(self.configuration.chain_name())
                .with_pricing_mode(PricingMode::PaymentLimited {
                    payment_amount: NATIVE_TRANSFER_GAS,
                    gas_price_tolerance: self.configuration.gas_price_tolerance(),
                    standard_payment: true
                })
                .with_secret_key(self.secret_key())
                .with_timestamp(timestamp)
                .build()
                .map_err(|_| LivenetError::InvalidTransaction)?
        ))
    }

    fn new_call_transaction(
        &self,
        to: Address,
        call_def: CallDef,
        timestamp: Timestamp
    ) -> Result<Transaction> {
        let package_hash = to
            .as_package_hash()
            .ok_or(LivenetError::InvalidTransferTarget(to))?;
        let transaction_builder = TransactionV1Builder::new_targeting_package(
            package_hash,
            None,
            call_def.entry_point(),
            TransactionRuntimeParams::VmCasperV1
        );
        let transaction_v1 = transaction_builder
            .with_ttl(self.configuration.ttl())
            .with_chain_name(self.configuration.chain_name())
            .with_pricing_mode(PricingMode::PaymentLimited {
                payment_amount: call_def.amount().as_u64() + self.gas.as_u64(),
                gas_price_tolerance: self.configuration.gas_price_tolerance(),
                standard_payment: true
            })
            .with_secret_key(self.secret_key())
            .with_timestamp(timestamp)
            .with_runtime_args(call_def.args().clone())
            .build()
            .map_err(|_| LivenetError::InvalidTransaction)?;
        Ok(Transaction::V1(transaction_v1))
    }

    fn pricing_mode(&self) -> PricingMode {
        PricingMode::PaymentLimited {
            payment_amount: self.gas.as_u64(),
            gas_price_tolerance: self.configuration.gas_price_tolerance(),
            standard_payment: true
        }
    }
}

/// What a transaction did, to name it in the gas report.
enum GasEntry {
    /// A native transfer, not part of the gas report.
    Transfer,
    /// A deploy of the wasm file of the given name: a contract installation or upgrade.
    WasmDeploy(String),
    /// A call of a contract entry point, direct or through the proxy.
    ContractCall(Address, CallDef)
}

impl GasEntry {
    fn into_report(self, gas: U512) -> Option<DeployReport> {
        match self {
            GasEntry::Transfer => None,
            GasEntry::WasmDeploy(file_name) => Some(DeployReport::WasmDeploy { gas, file_name }),
            GasEntry::ContractCall(contract_address, call_def) => Some(DeployReport::ContractCall {
                gas,
                contract_address,
                call_def
            })
        }
    }
}

/// The gas consumed by an executed transaction, in gas units like CasperVM reports it (the
/// motes charged are this times the gas price, plus whatever of the payment limit was not
/// refunded). A legacy (V1) result only carries its cost.
fn consumed_gas(result: &ExecutionResult) -> U512 {
    match result {
        ExecutionResult::V1(Failure { cost, .. }) | ExecutionResult::V1(Success { cost, .. }) => {
            *cost
        }
        ExecutionResult::V2(r) => r.consumed.value()
    }
}

/// Maps a failed `account_put_transaction` call to a [LivenetError].
///
/// The node rejects a transaction from an account that has never received CSPR with a terse
/// "no such addressable entity"; explain what that means, it is the most common first-deploy error.
fn put_transaction_error(e: casper_client::Error) -> LivenetError {
    match e {
        casper_client::Error::ResponseIsRpcError {
            rpc_method, error, ..
        } => {
            let data = error
                .data
                .map_or_else(|| "No data".to_string(), |d| d.to_string());
            let data = if data.contains("no such addressable entity") {
                format!(
                    "{data}. The sending account does not exist on chain yet: an account is \
                     created by the first transfer to it, so fund it with CSPR before deploying"
                )
            } else {
                data
            };
            LivenetError::RpcRequestError(rpc_method.to_string(), data)
        }
        _ => LivenetError::ExecutionError(format!("Failed to put transaction: {}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::{put_transaction_error, GasEntry, ProcessedTransaction};
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::CasperClient;
    use crate::error::LivenetError;
    use casper_types::bytesrepr::Bytes;
    use casper_types::contract_messages::{Message, MessagePayload, TopicNameHash};
    use casper_types::execution::execution_result_v1::ExecutionEffect;
    use casper_types::execution::{Effects, ExecutionResult, ExecutionResultV1, ExecutionResultV2};
    use casper_types::{account::AccountHash, Gas, InitiatorAddr, TransactionHash, U512};
    use casper_types::{contracts::ContractPackageHash, RuntimeArgs};
    use casper_types::{runtime_args, EntityAddr, PublicKey, SecretKey, Timestamp, Transaction};
    use odra_core::consts::PACKAGE_HASH_KEY_NAME_ARG;
    use odra_core::prelude::*;
    use odra_core::{CallDef, DeployReport};

    const CONTRACT: Address = Address::Contract(ContractPackageHash::new([1; 32]));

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
            state_root_hash: None
        })
    }

    /// An executed transaction that consumed `consumed` gas units out of a limit of 10 000 and
    /// was charged its whole limit.
    fn processed(consumed: u64, error_message: Option<&str>) -> ProcessedTransaction {
        ProcessedTransaction {
            execution_result: ExecutionResult::V2(Box::new(ExecutionResultV2 {
                initiator: InitiatorAddr::AccountHash(AccountHash::new([7; 32])),
                error_message: error_message.map(String::from),
                current_price: 1,
                limit: Gas::new(10_000),
                consumed: Gas::new(consumed),
                cost: U512::from(10_000),
                refund: U512::zero(),
                transfers: vec![],
                size_estimate: 0,
                effects: Effects::new()
            })),
            messages: vec![]
        }
    }

    fn hash() -> TransactionHash {
        TransactionHash::from_raw([2; 32])
    }

    fn call() -> CallDef {
        CallDef::new("increment", true, RuntimeArgs::new())
    }

    #[test]
    fn deploys_and_calls_are_reported_with_the_consumed_gas() {
        let client = client();
        let deploy = GasEntry::WasmDeploy(String::from("Counter.wasm"));
        client
            .process_transaction(processed(1_000, None), hash(), deploy)
            .unwrap();
        let call_entry = GasEntry::ContractCall(CONTRACT, call());
        client
            .process_transaction(processed(300, None), hash(), call_entry)
            .unwrap();
        assert_eq!(client.last_transaction_gas(), U512::from(300));

        let report: Vec<DeployReport> = client.gas_report().into_iter().collect();
        assert_eq!(report.len(), 2);
        match &report[0] {
            DeployReport::WasmDeploy { gas, file_name } => {
                assert_eq!(*gas, U512::from(1_000));
                assert_eq!(file_name, "Counter.wasm");
            }
            other => panic!("unexpected {other:?}")
        }
        match &report[1] {
            DeployReport::ContractCall {
                gas,
                contract_address,
                call_def
            } => {
                assert_eq!(*gas, U512::from(300));
                assert_eq!(*contract_address, CONTRACT);
                assert_eq!(*call_def, call());
            }
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn failed_call_is_reported_too() {
        let client = client();
        let entry = GasEntry::ContractCall(CONTRACT, call());
        let result =
            client.process_transaction(processed(10_000, Some("Out of gas error")), hash(), entry);
        assert!(matches!(result, Err(LivenetError::ExecutionError(_))));
        assert_eq!(client.last_transaction_gas(), U512::from(10_000));
        assert_eq!(client.gas_report().iter().count(), 1);
    }

    #[test]
    fn transfer_sets_the_last_gas_but_is_not_reported() {
        let client = client();
        client
            .process_transaction(
                processed(500, None),
                hash(),
                GasEntry::ContractCall(CONTRACT, call())
            )
            .unwrap();
        client
            .process_transaction(processed(100, None), hash(), GasEntry::Transfer)
            .unwrap();
        assert_eq!(client.last_transaction_gas(), U512::from(100));
        assert_eq!(client.gas_report().iter().count(), 1);
    }

    fn configuration(state_root_hash: Option<casper_types::Digest>) -> CasperClientConfiguration {
        CasperClientConfiguration {
            node_address: "http://localhost:1".to_string(),
            events_url: "http://localhost:1/events".to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![key(1), key(2)],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 3,
            ttl: 120,
            state_root_hash
        }
    }

    /// A test key generated from a fixed seed.
    fn key(seed: u8) -> SecretKey {
        SecretKey::ed25519_from_bytes([seed; 32]).unwrap()
    }

    /// A client with two test accounts and the gas set; nothing it is used for here reaches the
    /// node.
    fn signing_client() -> CasperClient {
        let mut client = CasperClient::new(configuration(None));
        client.set_gas(5);
        client
    }

    /// A client whose reads are pinned to a past state root hash: every transaction is refused
    /// before anything is sent.
    fn pinned_client(gas: u64) -> CasperClient {
        let mut client =
            CasperClient::new(configuration(Some(casper_types::Digest::hash(b"past"))));
        client.set_gas(gas);
        client
    }

    fn assert_refused_as_pinned<T: core::fmt::Debug>(result: Result<T, LivenetError>) {
        match result {
            Err(LivenetError::ClientError(message)) => assert!(
                message.starts_with("Transactions are disabled while reads are pinned"),
                "{message}"
            ),
            other => panic!("unexpected {other:?}")
        }
    }

    const ACCOUNT: Address = Address::Account(AccountHash::new([9; 32]));

    fn timestamp() -> Timestamp {
        Timestamp::from(1_000)
    }

    /// The payload of a V1 transaction, as the node receives it in JSON.
    fn payload(transaction: &Transaction) -> serde_json::Value {
        let Transaction::V1(v1) = transaction else {
            panic!("not a V1 transaction: {transaction:?}")
        };
        v1.verify().expect("signed by the initiator");
        serde_json::to_value(transaction).unwrap()["Version1"]["payload"].clone()
    }

    fn assert_signed_by(transaction: &Transaction, key: &SecretKey) {
        let json = serde_json::to_value(transaction).unwrap();
        let public_key = PublicKey::from(key).to_hex_string();
        assert_eq!(
            json["Version1"]["payload"]["initiator_addr"]["PublicKey"],
            public_key.as_str()
        );
        assert_eq!(
            json["Version1"]["approvals"][0]["signer"],
            public_key.as_str()
        );
        assert_eq!(json["Version1"]["approvals"].as_array().unwrap().len(), 1);
    }

    fn assert_common_fields(payload: &serde_json::Value) {
        assert_eq!(payload["chain_name"], "casper-net-1");
        assert_eq!(payload["ttl"], "2m");
        assert_eq!(payload["timestamp"], "1970-01-01T00:00:01.000Z");
        assert_eq!(payload["fields"]["scheduling"], "Standard");
    }

    #[test]
    fn wasm_deploy_is_an_install_session_paid_with_the_gas_set() {
        let client = signing_client();
        let args = runtime_args! { "a" => 1u32 };
        let transaction = client
            .new_wasm_deploy_transaction(Bytes::from(vec![1u8, 2]), args, timestamp())
            .unwrap();
        let payload = payload(&transaction);
        assert_common_fields(&payload);
        assert_signed_by(&transaction, &key(1));
        assert_eq!(
            payload["pricing_mode"],
            serde_json::json!({ "PaymentLimited": {
                "payment_amount": 5, "gas_price_tolerance": 3, "standard_payment": true
            }})
        );
        assert_eq!(
            payload["fields"]["target"],
            serde_json::json!({ "Session": {
                "is_install_upgrade": true, "module_bytes": "0102", "runtime": "VmCasperV1"
            }})
        );
        assert_eq!(payload["fields"]["entry_point"], "Call");
        assert_eq!(payload["fields"]["args"]["Named"][0][0], "a");
        assert_eq!(payload["fields"]["args"]["Named"][0][1]["parsed"], 1);
    }

    #[test]
    fn transfer_is_native_with_a_fixed_payment() {
        let client = signing_client();
        let transaction = client
            .new_transfer_transaction(ACCOUNT, U512::from(7), timestamp())
            .unwrap();
        let payload = payload(&transaction);
        assert_common_fields(&payload);
        assert_signed_by(&transaction, &key(1));
        assert_eq!(
            payload["pricing_mode"],
            serde_json::json!({ "PaymentLimited": {
                "payment_amount": 100_000_000u64, "gas_price_tolerance": 3, "standard_payment": true
            }})
        );
        assert_eq!(payload["fields"]["target"], "Native");
        assert_eq!(payload["fields"]["entry_point"], "Transfer");
        let args = &payload["fields"]["args"]["Named"];
        assert_eq!(args[0][0], "target");
        assert_eq!(args[0][1]["parsed"], "09".repeat(32));
        assert_eq!(args[1][0], "amount");
        assert_eq!(args[1][1]["parsed"], "7");
    }

    #[test]
    fn call_targets_the_package_and_pays_the_gas_plus_the_attached_value() {
        let client = signing_client();
        let call_def =
            CallDef::new("inc", true, runtime_args! { "b" => 2u8 }).with_amount(U512::from(10));
        let transaction = client
            .new_call_transaction(CONTRACT, call_def, timestamp())
            .unwrap();
        let payload = payload(&transaction);
        assert_common_fields(&payload);
        assert_signed_by(&transaction, &key(1));
        // Records the current behaviour: the attached value is added to the payment limit of a
        // direct call. HostEnv sends calls with a value through the proxy instead.
        assert_eq!(
            payload["pricing_mode"],
            serde_json::json!({ "PaymentLimited": {
                "payment_amount": 15, "gas_price_tolerance": 3, "standard_payment": true
            }})
        );
        assert_eq!(
            payload["fields"]["target"],
            serde_json::json!({ "Stored": {
                "id": { "ByPackageHash": { "addr": "01".repeat(32), "version": null } },
                "runtime": "VmCasperV1"
            }})
        );
        assert_eq!(
            payload["fields"]["entry_point"],
            serde_json::json!({ "Custom": "inc" })
        );
        assert_eq!(payload["fields"]["args"]["Named"][0][0], "b");
        assert_eq!(payload["fields"]["args"]["Named"][0][1]["parsed"], 2);
    }

    #[test]
    fn transactions_are_signed_by_the_selected_caller() {
        let mut client = signing_client();
        let second = client.get_account(1);
        client.set_caller(second);
        let transaction = client
            .new_transfer_transaction(ACCOUNT, U512::one(), timestamp())
            .unwrap();
        assert_signed_by(&transaction, &key(2));
    }

    #[test]
    fn transfer_to_a_contract_is_refused() {
        let client = signing_client();
        assert!(matches!(
            client.new_transfer_transaction(CONTRACT, U512::one(), timestamp()),
            Err(LivenetError::InvalidTransferTarget(CONTRACT))
        ));
    }

    #[test]
    fn call_of_an_account_is_refused() {
        let client = signing_client();
        // Records the current behaviour: the error says "transfer" for a contract call.
        assert!(matches!(
            client.new_call_transaction(ACCOUNT, call(), timestamp()),
            Err(LivenetError::InvalidTransferTarget(ACCOUNT))
        ));
    }

    fn deploy_args() -> RuntimeArgs {
        runtime_args! { PACKAGE_HASH_KEY_NAME_ARG => "counter_package_hash".to_string() }
    }

    #[test]
    fn deploy_needs_the_package_hash_key_name() {
        let client = pinned_client(5);
        let missing = client.deploy_wasm("Counter", RuntimeArgs::new(), timestamp(), vec![]);
        match missing {
            Err(LivenetError::ExecutionError(message)) => assert_eq!(
                message,
                "Missing required argument: odra_cfg_package_hash_key_name"
            ),
            other => panic!("unexpected {other:?}")
        }
        let not_a_string = runtime_args! { PACKAGE_HASH_KEY_NAME_ARG => 1u8 };
        match client.deploy_wasm("Counter", not_a_string, timestamp(), vec![]) {
            Err(LivenetError::ExecutionError(message)) => assert!(
                message.starts_with("Failed to parse odra_cfg_package_hash_key_name argument"),
                "{message}"
            ),
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn deploy_needs_the_gas() {
        let client = pinned_client(0);
        assert!(matches!(
            client.deploy_wasm("Counter", deploy_args(), timestamp(), vec![]),
            Err(LivenetError::GasNotSet)
        ));
    }

    #[test]
    fn transactions_are_refused_while_reads_are_pinned() {
        let client = pinned_client(5);
        assert_refused_as_pinned(client.deploy_wasm("Counter", deploy_args(), timestamp(), vec![]));
        assert_refused_as_pinned(client.transfer(ACCOUNT, U512::one(), timestamp()));
        assert_refused_as_pinned(client.deploy_entrypoint_call(CONTRACT, call(), timestamp()));
        assert_refused_as_pinned(client.deploy_entrypoint_call_with_proxy(
            CONTRACT,
            call(),
            timestamp()
        ));
        assert_eq!(client.gas_report().iter().count(), 0);
    }

    #[test]
    fn proxy_call_needs_a_contract() {
        let client = pinned_client(5);
        match client.deploy_entrypoint_call_with_proxy(ACCOUNT, call(), timestamp()) {
            Err(LivenetError::ExecutionError(message)) => {
                assert!(
                    message.contains("is not a contract package hash"),
                    "{message}"
                )
            }
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn processed_transaction_drops_the_cached_state_root_hash() {
        let client = signing_client();
        client.cache_state_root_hash(casper_types::Digest::hash(b"before"));
        client
            .process_transaction(processed(1, None), hash(), GasEntry::Transfer)
            .unwrap();
        assert_eq!(client.cached_state_root_hash(), None);
    }

    #[test]
    fn messages_of_a_processed_transaction_are_recorded() {
        let client = signing_client();
        let entity = EntityAddr::SmartContract([3; 32]);
        let payload = Bytes::from(vec![1u8, 2, 3]);
        let mut processed = processed(1, None);
        processed.messages = vec![Message::new(
            entity,
            MessagePayload::Bytes(payload.clone()),
            "odra_events".to_string(),
            TopicNameHash::new([0x4d; 32]),
            0,
            0
        )];
        client
            .process_transaction(processed, hash(), GasEntry::Transfer)
            .unwrap();
        assert_eq!(client.recorded_native_events_count(&[entity]), 1);
        assert_eq!(client.recorded_native_event(&[entity], 0), Some(payload));
    }

    #[test]
    fn failed_transaction_returns_the_node_message() {
        let client = signing_client();
        let result = client.process_transaction(
            processed(1, Some("User error: 1")),
            hash(),
            GasEntry::Transfer
        );
        match result {
            Err(error @ LivenetError::ExecutionError(_)) => {
                assert_eq!(error.error_message(), "User error: 1")
            }
            other => panic!("unexpected {other:?}")
        }
    }

    fn processed_v1(cost: u64, error_message: Option<&str>) -> ProcessedTransaction {
        let effect = ExecutionEffect::default();
        let cost = U512::from(cost);
        let execution_result = match error_message {
            None => ExecutionResultV1::Success {
                effect,
                transfers: vec![],
                cost
            },
            Some(message) => ExecutionResultV1::Failure {
                effect,
                transfers: vec![],
                cost,
                error_message: message.to_string()
            }
        };
        ProcessedTransaction {
            execution_result: ExecutionResult::V1(execution_result),
            messages: vec![]
        }
    }

    #[test]
    fn legacy_results_report_their_cost() {
        let client = signing_client();
        let entry = GasEntry::ContractCall(CONTRACT, call());
        client
            .process_transaction(processed_v1(700, None), hash(), entry)
            .unwrap();
        assert_eq!(client.last_transaction_gas(), U512::from(700));
        let entry = GasEntry::ContractCall(CONTRACT, call());
        let failed =
            client.process_transaction(processed_v1(900, Some("User error: 2")), hash(), entry);
        match failed {
            Err(error @ LivenetError::ExecutionError(_)) => {
                assert_eq!(error.error_message(), "User error: 2")
            }
            other => panic!("unexpected {other:?}")
        }
        assert_eq!(client.last_transaction_gas(), U512::from(900));
        assert_eq!(client.gas_report().iter().count(), 2);
    }

    fn put_error(data: Option<serde_json::Value>) -> casper_client::Error {
        casper_client::Error::ResponseIsRpcError {
            rpc_id: casper_client::JsonRpcId::String("1".to_string()),
            rpc_method: "account_put_transaction",
            error: serde_json::from_value(serde_json::json!({
                "code": -32008,
                "message": "Invalid transaction",
                "data": data
            }))
            .unwrap()
        }
    }

    #[test]
    fn rejected_transaction_keeps_the_rpc_method_and_data() {
        match put_transaction_error(put_error(Some(serde_json::json!("invalid approval")))) {
            LivenetError::RpcRequestError(method, data) => {
                assert_eq!(method, "account_put_transaction");
                assert_eq!(data, "\"invalid approval\"");
            }
            other => panic!("unexpected {other:?}")
        }
        match put_transaction_error(put_error(None)) {
            LivenetError::RpcRequestError(_, data) => assert_eq!(data, "No data"),
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn unknown_sender_is_explained() {
        let data = serde_json::json!("the transaction was invalid: no such addressable entity");
        match put_transaction_error(put_error(Some(data))) {
            LivenetError::RpcRequestError(_, data) => {
                assert!(data.starts_with("\"the transaction was invalid"), "{data}");
                assert!(
                    data.contains("fund it with CSPR before deploying"),
                    "{data}"
                );
            }
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn other_put_failures_are_execution_errors() {
        let error = casper_client::Error::EmptyKeygenPath;
        let expected = format!("Failed to put transaction: {error}");
        match put_transaction_error(error) {
            LivenetError::ExecutionError(message) => assert_eq!(message, expected),
            other => panic!("unexpected {other:?}")
        }
    }
}
