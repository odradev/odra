//! Transaction building and deployment methods.

use crate::casper_client::multisig::{take_signing_round, SigningPlan};
use crate::casper_client::rpc;
use crate::casper_client::transaction_watcher::ProcessedTransaction;
use crate::casper_client::Result;
use crate::error::LivenetError;
use crate::log;
use crate::utils::block_on;
use casper_client::cli::TransactionV1Builder;
use casper_client::rpcs::results::PutTransactionResult;
use casper_types::bytesrepr::{Bytes, ToBytes};
use casper_types::execution::ExecutionResultV1::{Failure, Success};
use casper_types::{
    execution::ExecutionResult, runtime_args, PricingMode, RuntimeArgs, TimeDiff, Timestamp,
    Transaction, TransactionHash, TransactionRuntimeParams, TransferTarget, U512
};
use odra_core::consts::{
    AMOUNT_ARG, ARGS_ARG, ATTACHED_VALUE_ARG, ENTRY_POINT_ARG, PACKAGE_HASH_ARG,
    PACKAGE_HASH_KEY_NAME_ARG
};
use odra_core::prelude::*;
use odra_core::{CallDef, DeployReport};
use std::time::Duration;

/// Gas amount used for native transfers.
const NATIVE_TRANSFER_GAS: u64 = 100_000_000u64;

/// Transaction methods implementation for CasperClient.
///
/// Every transaction is built unsigned with [Self::initiator] as its initiator, signed by the
/// keys of the [SigningPlan] (the active key, or the loaded associated keys of the account set by
/// `ODRA_CASPER_LIVENET_ACCOUNT`), and submitted: sent to the node, or, when those keys do not
/// reach the account's `deployment` threshold, handed to the signing transport to collect the
/// other signatures. Either way the client waits until the node has executed it.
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
        let plan = self.signing_plan_async().await?;
        let unsigned = self.new_transfer_transaction(
            to,
            amount,
            timestamp,
            self.ttl_for(plan.as_ref()).await
        )?;
        let transaction = self.sign_transaction(unsigned, plan.as_ref());
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        self.submit(transaction, plan.as_ref(), GasEntry::Transfer)
            .await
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

        let plan = self.signing_plan_async().await?;
        let unsigned = self.new_wasm_deploy_transaction(
            Bytes::from(wasm_bytes),
            args,
            timestamp,
            self.ttl_for(plan.as_ref()).await
        )?;
        let transaction = self.sign_transaction(unsigned, plan.as_ref());
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        let entry = GasEntry::WasmDeploy(format!("{}.wasm", contract_name));
        self.submit(transaction, plan.as_ref(), entry).await?;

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

        let plan = self.signing_plan_async().await?;
        let unsigned = self.new_wasm_deploy_transaction(
            module_bytes,
            args,
            timestamp,
            self.ttl_for(plan.as_ref()).await
        )?;
        let transaction = self.sign_transaction(unsigned, plan.as_ref());
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        self.submit(transaction, plan.as_ref(), entry).await?;
        // The proxy stores the result under the account the transaction ran as.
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

        check_direct_call(&call_def)?;
        let entry = GasEntry::ContractCall(addr, call_def.clone());
        let plan = self.signing_plan_async().await?;
        let unsigned = self.new_call_transaction(
            addr,
            call_def,
            timestamp,
            self.ttl_for(plan.as_ref()).await
        )?;
        let transaction = self.sign_transaction(unsigned, plan.as_ref());
        log::debug(serde_json::to_string_pretty(&transaction).unwrap());
        self.submit(transaction, plan.as_ref(), entry).await?;
        Ok(
            ().to_bytes()
                .expect("Couldn't serialize (). This shouldn't happen.")
                .into()
        )
    }

    /// Sends a signed transaction, or hands it to the signing transport when its signers do not
    /// reach the account's `deployment` threshold, and waits until the node has executed it.
    async fn submit(
        &self,
        transaction: Transaction,
        plan: Option<&SigningPlan>,
        entry: GasEntry
    ) -> Result<TransactionHash> {
        self.ensure_not_pinned()?;
        let collect = plan.filter(|plan| !plan.reaches_deployment());
        if let Some(plan) = collect {
            if self.signing_transport.is_none() {
                return Err(match &self.signing_transport_error {
                    Some(why) => no_signing_transport(plan, why),
                    None => not_enough_weight(plan)
                });
            }
            // Nothing is published when this would be one round of signatures too many.
            take_signing_round(plan)?;
        }

        log::debug("[TX] Starting event watcher before sending transaction...");
        let watch = self.watcher.start_watching().await?;
        let (transaction_hash, watch) = match (collect, &self.signing_transport) {
            (Some(plan), Some(transport)) => {
                transport.publish(&transaction).map_err(|e| {
                    LivenetError::ExecutionError(format!(
                        "Couldn't hand the transaction to the signing transport: {e}"
                    ))
                })?;
                let transaction_hash = transaction.hash();
                let ttl = self.ttl_for(Some(plan)).await;
                log::info(format!(
                    "Transaction {} waits for {} more weight from the other associated keys of {}; \
                     it expires in {}.",
                    transaction_hash.to_hex_string(),
                    plan.missing_weight(),
                    plan.account.to_formatted_string(),
                    ttl
                ));
                if let Some(instructions) = self
                    .signing_transport_config
                    .instructions(&transaction_hash.to_hex_string())
                {
                    log::info(instructions);
                }
                log::info(format!(
                    "Waiting until the node executes it (at most {ttl}, until it expires)."
                ));
                let wait = Duration::from_millis(ttl.millis());
                (transaction_hash, watch.with_timeout(wait))
            }
            _ => {
                log::debug("[TX] Event watcher ready, now sending transaction...");
                let response = self
                    .rpc_call::<PutTransactionResult>(
                        rpc::PUT_TRANSACTION,
                        rpc::params::put_transaction(&transaction)
                    )
                    .await
                    .map_err(put_transaction_error)?;
                (response.result.transaction_hash, watch)
            }
        };
        log::debug(format!(
            "[TX] Waiting for transaction {}",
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
        // The transaction changed the global state; the next query must see its block's root.
        self.transaction_executed_in(processed.block_hash);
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

    /// An unsigned session transaction running `transaction_bytes`.
    pub(crate) fn new_wasm_deploy_transaction(
        &self,
        transaction_bytes: Bytes,
        args: RuntimeArgs,
        timestamp: Timestamp,
        ttl: TimeDiff
    ) -> Result<Transaction> {
        let transaction_builder = TransactionV1Builder::new_session(
            true,
            transaction_bytes,
            TransactionRuntimeParams::VmCasperV1
        );
        Ok(Transaction::V1(
            transaction_builder
                .with_runtime_args(args)
                .with_ttl(ttl)
                .with_chain_name(self.configuration.chain_name())
                .with_pricing_mode(self.pricing_mode())
                .with_initiator_addr(self.initiator())
                .with_timestamp(timestamp)
                .build()
                .map_err(|_| LivenetError::InvalidTransaction)?
        ))
    }

    /// An unsigned native transfer.
    pub(crate) fn new_transfer_transaction(
        &self,
        to: Address,
        amount: U512,
        timestamp: Timestamp,
        ttl: TimeDiff
    ) -> Result<Transaction> {
        let target = TransferTarget::AccountHash(
            *to.as_account_hash()
                .ok_or(LivenetError::InvalidTransferTarget(to))?
        );
        let transaction_builder = TransactionV1Builder::new_transfer(amount, None, target, None)
            .map_err(|_| LivenetError::SerializationError)?;
        Ok(Transaction::V1(
            transaction_builder
                .with_ttl(ttl)
                .with_chain_name(self.configuration.chain_name())
                .with_pricing_mode(PricingMode::PaymentLimited {
                    payment_amount: NATIVE_TRANSFER_GAS,
                    gas_price_tolerance: self.configuration.gas_price_tolerance(),
                    standard_payment: true
                })
                .with_initiator_addr(self.initiator())
                .with_timestamp(timestamp)
                .build()
                .map_err(|_| LivenetError::InvalidTransaction)?
        ))
    }

    /// An unsigned call of a stored contract's entry point.
    pub(crate) fn new_call_transaction(
        &self,
        to: Address,
        call_def: CallDef,
        timestamp: Timestamp,
        ttl: TimeDiff
    ) -> Result<Transaction> {
        check_direct_call(&call_def)?;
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
            .with_ttl(ttl)
            .with_chain_name(self.configuration.chain_name())
            .with_pricing_mode(self.pricing_mode())
            .with_initiator_addr(self.initiator())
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

/// A stored contract call has no way to carry a value: only the proxy, a session, moves tokens
/// to the called contract. The payment is the gas, never the value.
fn check_direct_call(call_def: &CallDef) -> Result<()> {
    if call_def.amount().is_zero() {
        Ok(())
    } else {
        Err(LivenetError::ExecutionError(String::from(
            "A direct contract call cannot attach a value, call through the proxy instead"
        )))
    }
}

/// The error for a transaction the loaded keys cannot send alone, without a signing transport.
fn not_enough_weight(plan: &SigningPlan) -> LivenetError {
    LivenetError::ExecutionError(format!(
        "The loaded keys weigh {} of the {} that account {} needs to send a transaction \
         (its deployment threshold); {} more weight must sign. Collect the other signatures \
         through a signing transport: {}=offline:<dir> (odra-cli --offline <dir>) on any \
         network, or cspr-cloud on casper-test and casper (odra-cli's default there).",
        plan.weight,
        plan.deployment,
        plan.account.to_formatted_string(),
        plan.missing_weight(),
        super::ENV_SIGNING_TRANSPORT
    ))
}

/// The loaded keys do not reach `deployment` and the configured signing transport could not be
/// built, for the reason `why`.
fn no_signing_transport(plan: &SigningPlan, why: &str) -> LivenetError {
    LivenetError::ExecutionError(format!(
        "The loaded keys weigh {} of the {} that account {} needs to send a transaction, so it \
         must wait for the other signatures, but the signing transport is not available: {why}",
        plan.weight,
        plan.deployment,
        plan.account.to_formatted_string()
    ))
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
    use super::{GasEntry, ProcessedTransaction};
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::multisig::SigningPlan;
    use crate::casper_client::transaction_watcher::TransactionWatcher;
    use crate::casper_client::CasperClient;
    use crate::error::LivenetError;
    use casper_types::execution::{Effects, ExecutionResult, ExecutionResultV2};
    use casper_types::{account::AccountHash, Gas, InitiatorAddr, TransactionHash, U512};
    use casper_types::{contracts::ContractPackageHash, RuntimeArgs, SecretKey, Timestamp};
    use casper_types::{PublicKey, TimeDiff, Transaction};
    use odra_core::prelude::*;
    use odra_core::{CallDef, DeployReport};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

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
            state_root_hash: None,
            account: None,
            signing_transport: Default::default()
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
            messages: vec![],
            block_hash: None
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

    /// A client with one test account and the gas set to 5; nothing it is used for here
    /// reaches the node.
    fn direct_call_client() -> CasperClient {
        let mut client = CasperClient::new(CasperClientConfiguration {
            secret_keys: vec![casper_types::SecretKey::ed25519_from_bytes([1; 32]).unwrap()],
            ..client().configuration
        });
        client.set_gas(5);
        client
    }

    fn payment_of(transaction: &casper_types::Transaction) -> u64 {
        let json = serde_json::to_value(transaction).unwrap();
        json["Version1"]["payload"]["pricing_mode"]["PaymentLimited"]["payment_amount"]
            .as_u64()
            .unwrap()
    }

    #[test]
    fn direct_call_pays_the_gas() {
        let client = direct_call_client();
        let call_def = CallDef::new("inc", true, RuntimeArgs::new());
        let transaction = client
            .new_call_transaction(
                CONTRACT,
                call_def,
                casper_types::Timestamp::from(1_000),
                casper_types::TimeDiff::from_seconds(300)
            )
            .unwrap();
        assert_eq!(payment_of(&transaction), 5);
    }

    fn assert_value_rejected<T: core::fmt::Debug>(result: Result<T, LivenetError>) {
        match result {
            Err(LivenetError::ExecutionError(message)) => assert_eq!(
                message,
                "A direct contract call cannot attach a value, call through the proxy instead"
            ),
            other => panic!("unexpected {other:?}")
        }
    }

    #[test]
    fn direct_call_with_a_value_is_rejected() {
        let client = direct_call_client();
        let call_def = CallDef::new("inc", true, RuntimeArgs::new()).with_amount(U512::from(10));
        assert_value_rejected(client.new_call_transaction(
            CONTRACT,
            call_def,
            casper_types::Timestamp::from(1_000),
            casper_types::TimeDiff::from_seconds(300)
        ));
    }

    #[test]
    fn direct_call_with_a_value_above_u64_max_is_rejected_without_a_panic() {
        let client = direct_call_client();
        let call_def = CallDef::new("inc", true, RuntimeArgs::new()).with_amount(U512::MAX);
        assert_value_rejected(client.deploy_entrypoint_call(
            CONTRACT,
            call_def,
            casper_types::Timestamp::from(1_000)
        ));
    }

    /// A node on a local port that answers `account_put_transaction` and serves the events
    /// stream. Like a fast node, it processes a transaction before it answers the request: the
    /// `TransactionProcessed` event goes only to the streams that are open when the transaction
    /// arrives, as a node broadcasts to its current subscribers.
    struct FastNode {
        url: String,
        requests: Arc<Mutex<Vec<String>>>
    }

    impl FastNode {
        fn start(execution_result: ExecutionResult) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let streams = Arc::new(Mutex::new(Vec::new()));
            let execution_result = Arc::new(serde_json::to_value(execution_result).unwrap());
            let log = requests.clone();
            std::thread::spawn(move || {
                for connection in listener.incoming().flatten() {
                    let (log, streams) = (log.clone(), streams.clone());
                    let execution_result = execution_result.clone();
                    std::thread::spawn(move || {
                        Self::serve(connection, &log, &streams, &execution_result)
                    });
                }
            });
            Self { url, requests }
        }

        /// The requests received so far, as `METHOD /path`, in arrival order.
        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }

        fn serve(
            mut connection: TcpStream,
            log: &Mutex<Vec<String>>,
            streams: &Mutex<Vec<TcpStream>>,
            execution_result: &serde_json::Value
        ) {
            let mut reader = BufReader::new(connection.try_clone().unwrap());
            let mut request_line = String::new();
            reader.read_line(&mut request_line).unwrap();
            let mut content_length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = header.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = value.trim().parse().unwrap();
                    }
                }
            }
            let request: Vec<&str> = request_line.split_whitespace().take(2).collect();
            log.lock().unwrap().push(request.join(" "));

            if request[0] == "GET" {
                connection
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                    .unwrap();
                streams.lock().unwrap().push(connection);
                return;
            }

            let mut body = vec![0; content_length];
            reader.read_exact(&mut body).unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let hash = &body["params"]["transaction"]["Version1"]["hash"];
            let event = serde_json::json!({
                "TransactionProcessed": {
                    "transaction_hash": { "Version1": hash },
                    "execution_result": execution_result
                }
            });
            for stream in streams.lock().unwrap().iter_mut() {
                let _ = stream.write_all(format!("data: {event}\n\n").as_bytes());
            }
            let response = serde_json::json!({
                "jsonrpc": "2.0",
                "id": body["id"],
                "result": { "api_version": "2.0.0", "transaction_hash": { "Version1": hash } }
            })
            .to_string();
            write!(
                connection,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
        }
    }

    /// A client of `node` with a throwaway key, waiting at most `timeout` for a transaction.
    fn client_of(node: &FastNode, timeout: Duration) -> CasperClient {
        let mut client = CasperClient::new(CasperClientConfiguration {
            node_address: node.url.clone(),
            events_url: format!("{}/events", node.url),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![SecretKey::ed25519_from_bytes([7; 32]).unwrap()],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: None,
            account: None,
            signing_transport: Default::default()
        });
        client.watcher = TransactionWatcher::new(&client.configuration, timeout);
        client
    }

    #[test]
    fn the_events_stream_is_open_before_the_transaction_is_sent() {
        let node = FastNode::start(processed(100, None).execution_result);
        let client = client_of(&node, Duration::from_secs(2));
        let to = Address::Account(AccountHash::new([2; 32]));

        let result = client.transfer(to, U512::from(1), Timestamp::now());

        let requests = node.requests();
        assert_eq!(requests.len(), 2, "{requests:?}");
        assert_eq!(requests[0], "GET /events", "{requests:?}");
        assert!(requests[1].starts_with("POST "), "{requests:?}");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(client.last_transaction_gas(), U512::from(100));
    }

    /// A multisig account: key 1 owns it, keys 1, 2 and 3 weigh 1 each, deployment is 2.
    fn multisig_plan(signers: &[u8], weight: u32) -> SigningPlan {
        SigningPlan {
            account: PublicKey::from(&key(1)).to_account_hash(),
            signers: signers.iter().map(|n| PublicKey::from(&key(*n))).collect(),
            weight,
            deployment: 2,
            key_management: 2,
            skipped: vec![]
        }
    }

    fn key(n: u8) -> SecretKey {
        SecretKey::ed25519_from_bytes([n; 32]).unwrap()
    }

    /// A client of `node_url` running as key 1's account with keys 2 and 3 loaded.
    fn account_client(node_url: &str) -> CasperClient {
        let mut client = CasperClient::new(CasperClientConfiguration {
            node_address: node_url.to_string(),
            events_url: format!("{node_url}/events"),
            secret_keys: vec![key(2), key(3)],
            account: Some(PublicKey::from(&key(1)).to_account_hash()),
            ..client().configuration
        });
        client.watcher = TransactionWatcher::new(&client.configuration, Duration::from_secs(2));
        client
    }

    #[test]
    fn a_transaction_of_the_account_is_built_unsigned_and_signed_by_its_associated_keys() {
        let client = account_client("http://localhost:1");
        let account = PublicKey::from(&key(1)).to_account_hash();
        assert_eq!(client.initiator(), InitiatorAddr::AccountHash(account));
        assert_eq!(client.caller(), Address::Account(account));
        let to = Address::Account(AccountHash::new([2; 32]));
        let unsigned = client
            .new_transfer_transaction(
                to,
                U512::from(1),
                Timestamp::from(1_000),
                TimeDiff::from_seconds(60)
            )
            .unwrap();
        assert!(unsigned.approvals().is_empty());
        let Transaction::V1(v1) = &unsigned else {
            panic!("not a V1")
        };
        assert_eq!(v1.initiator_addr(), &InitiatorAddr::AccountHash(account));

        // Only key 3 is in the plan: key 2 does not sign.
        let one = client.sign_transaction(unsigned.clone(), Some(&multisig_plan(&[3], 1)));
        assert_eq!(
            one.signers(),
            [PublicKey::from(&key(3)).to_account_hash()].into()
        );
        let both = client.sign_transaction(unsigned.clone(), Some(&multisig_plan(&[2, 3], 2)));
        assert_eq!(both.approvals().len(), 2);
        assert_eq!(both.hash(), unsigned.hash());
        both.verify().unwrap();
    }

    #[test]
    fn without_an_account_the_transaction_is_what_the_builder_signed_before() {
        let client = direct_call_client();
        let to = Address::Account(AccountHash::new([2; 32]));
        let timestamp = Timestamp::from(1_000);
        let ttl = TimeDiff::from_seconds(300);
        let unsigned = client
            .new_transfer_transaction(to, U512::from(1), timestamp, ttl)
            .unwrap();
        let signed = client.sign_transaction(unsigned, None);
        // What new_transfer_transaction built before: initiator and signature from the key.
        let before = casper_client::cli::TransactionV1Builder::new_transfer(
            U512::from(1),
            None,
            casper_types::TransferTarget::AccountHash(AccountHash::new([2; 32])),
            None
        )
        .unwrap()
        .with_ttl(ttl)
        .with_chain_name("casper-net-1")
        .with_pricing_mode(casper_types::PricingMode::PaymentLimited {
            payment_amount: super::NATIVE_TRANSFER_GAS,
            gas_price_tolerance: 1,
            standard_payment: true
        })
        .with_secret_key(client.secret_key())
        .with_timestamp(timestamp)
        .build()
        .unwrap();
        assert_eq!(signed, Transaction::V1(before));
        assert_eq!(crate::utils::block_on(client.ttl_for(None)), ttl);
    }

    #[test]
    fn keys_below_deployment_without_a_transport_are_refused_before_sending() {
        // Nothing listens at localhost:1: the refusal comes before any request.
        let client = account_client("http://localhost:1");
        let plan = multisig_plan(&[2], 1);
        // Without a transport the transaction is refused, so the chainspec is not read for it.
        assert_eq!(
            crate::utils::block_on(client.ttl_for(Some(&plan))),
            TimeDiff::from_seconds(300)
        );
        let unsigned = client
            .new_transfer_transaction(
                Address::Account(AccountHash::new([2; 32])),
                U512::from(1),
                Timestamp::now(),
                crate::utils::block_on(client.ttl_for(Some(&plan)))
            )
            .unwrap();
        let transaction = client.sign_transaction(unsigned, Some(&plan));
        let result =
            crate::utils::block_on(client.submit(transaction, Some(&plan), GasEntry::Transfer));
        match result {
            Err(LivenetError::ExecutionError(message)) => {
                assert!(message.contains("weigh 1 of the 2"), "{message}");
                assert!(message.contains("1 more weight"), "{message}");
            }
            other => panic!("unexpected {other:?}")
        }
    }

    /// A signing transport that plays CSPR.cloud: on publish, the second signer adds its
    /// approval and the transaction goes to the node.
    struct AutoSubmit {
        node_url: String,
        other_signers: Vec<SecretKey>,
        published: Arc<Mutex<Vec<casper_types::Transaction>>>
    }

    impl odra_casper_signing::SigningTransport for AutoSubmit {
        fn publish(
            &self,
            transaction: &casper_types::Transaction
        ) -> Result<(), odra_casper_signing::Error> {
            self.published.lock().unwrap().push(transaction.clone());
            let mut transaction = transaction.clone();
            for signer in &self.other_signers {
                transaction.sign(signer);
            }
            let body = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "account_put_transaction",
                "params": { "transaction": transaction }
            })
            .to_string();
            let address = self.node_url.trim_start_matches("http://");
            let mut stream = TcpStream::connect(address).unwrap();
            write!(
                stream,
                "POST /rpc HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            Ok(())
        }

        fn add_approval(
            &self,
            _: &TransactionHash,
            _: casper_types::Approval
        ) -> Result<(), odra_casper_signing::Error> {
            unreachable!()
        }

        fn fetch(
            &self,
            _: &TransactionHash
        ) -> Result<casper_types::Transaction, odra_casper_signing::Error> {
            unreachable!()
        }
    }

    #[test]
    fn keys_below_deployment_hand_the_transaction_to_the_transport_and_wait_for_it() {
        let _serial = crate::casper_client::multisig::ROUNDS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let node = FastNode::start(processed(100, None).execution_result);
        let mut client = account_client(&node.url);
        let published = Arc::new(Mutex::new(Vec::new()));
        client.set_signing_transport(Box::new(AutoSubmit {
            node_url: node.url.clone(),
            other_signers: vec![key(1)],
            published: published.clone()
        }));
        // The node's max_ttl, as if read from its chainspec (the fast node only takes puts).
        *client.max_ttl.borrow_mut() = Some(TimeDiff::from_seconds(5400));
        let plan = multisig_plan(&[2], 1);
        let ttl = crate::utils::block_on(client.ttl_for(Some(&plan)));
        assert_eq!(ttl, TimeDiff::from_seconds(5400));
        let unsigned = client
            .new_transfer_transaction(
                Address::Account(AccountHash::new([2; 32])),
                U512::from(1),
                Timestamp::now(),
                ttl
            )
            .unwrap();
        let transaction = client.sign_transaction(unsigned, Some(&plan));
        let hash = crate::utils::block_on(client.submit(
            transaction.clone(),
            Some(&plan),
            GasEntry::Transfer
        ))
        .unwrap();

        assert_eq!(hash, transaction.hash());
        // The client did not send it itself: the node got the events stream request and the
        // transport's put.
        let requests = node.requests();
        assert_eq!(requests, vec!["GET /events", "POST /rpc"], "{requests:?}");
        let published = published.lock().unwrap();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].approvals().len(), 1);
        assert_eq!(client.last_transaction_gas(), U512::from(100));
    }

    #[test]
    fn with_no_local_weight_every_signature_comes_through_the_transport() {
        let _serial = crate::casper_client::multisig::ROUNDS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // The account's own key was removed: key 1 is loaded but signs nothing, and the
        // transaction reaches the transport unsigned; keys 2 and 3 sign it there.
        let node = FastNode::start(processed(100, None).execution_result);
        let mut client = account_client(&node.url);
        let published = Arc::new(Mutex::new(Vec::new()));
        client.set_signing_transport(Box::new(AutoSubmit {
            node_url: node.url.clone(),
            other_signers: vec![key(2), key(3)],
            published: published.clone()
        }));
        *client.max_ttl.borrow_mut() = Some(TimeDiff::from_seconds(5400));
        let plan = multisig_plan(&[], 0);
        assert_eq!(plan.missing_weight(), 2);
        let unsigned = client
            .new_transfer_transaction(
                Address::Account(AccountHash::new([2; 32])),
                U512::from(1),
                Timestamp::now(),
                crate::utils::block_on(client.ttl_for(Some(&plan)))
            )
            .unwrap();
        let transaction = client.sign_transaction(unsigned, Some(&plan));
        assert!(transaction.approvals().is_empty());

        let hash = crate::utils::block_on(client.submit(
            transaction.clone(),
            Some(&plan),
            GasEntry::Transfer
        ))
        .unwrap();

        assert_eq!(hash, transaction.hash());
        assert_eq!(node.requests(), vec!["GET /events", "POST /rpc"]);
        assert!(published.lock().unwrap()[0].approvals().is_empty());
        assert_eq!(client.last_transaction_gas(), U512::from(100));
    }

    #[test]
    fn a_transaction_over_the_round_limit_is_refused_before_it_is_published() {
        let _serial = crate::casper_client::multisig::ROUNDS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let node = FastNode::start(processed(100, None).execution_result);
        let mut client = account_client(&node.url);
        let published = Arc::new(Mutex::new(Vec::new()));
        client.set_signing_transport(Box::new(AutoSubmit {
            node_url: node.url.clone(),
            other_signers: vec![key(1)],
            published: published.clone()
        }));
        *client.max_ttl.borrow_mut() = Some(TimeDiff::from_seconds(5400));
        let plan = multisig_plan(&[2], 1);
        let send = |amount: u64| {
            let unsigned = client
                .new_transfer_transaction(
                    Address::Account(AccountHash::new([2; 32])),
                    U512::from(amount),
                    Timestamp::now(),
                    TimeDiff::from_seconds(5400)
                )
                .unwrap();
            let transaction = client.sign_transaction(unsigned, Some(&plan));
            crate::utils::block_on(client.submit(transaction, Some(&plan), GasEntry::Transfer))
        };

        {
            let _limit = crate::casper_client::multisig::limit_signing_rounds(
                1,
                "scenario `pay` declares SINGLE_TX, so it may send one transaction"
            );
            send(1).unwrap();
            match send(2) {
                Err(LivenetError::ExecutionError(message)) => {
                    assert!(
                        message.starts_with(
                            "Refused before sending: scenario `pay` declares SINGLE_TX"
                        ),
                        "{message}"
                    );
                    assert!(message.contains("another round of signatures"), "{message}");
                }
                other => panic!("unexpected {other:?}")
            }
            // The second one reached neither the transport nor the node.
            assert_eq!(published.lock().unwrap().len(), 1);
            assert_eq!(node.requests(), vec!["GET /events", "POST /rpc"]);
        }

        // Without the limit, transactions go to the transport again.
        send(3).unwrap();
        assert_eq!(published.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_configured_transport_that_cannot_be_built_is_reported_when_it_is_needed() {
        // An offline directory under a file cannot be created.
        let file = std::env::temp_dir().join(format!("odra-not-a-dir-{}", std::process::id()));
        std::fs::write(&file, b"").unwrap();
        let client = CasperClient::new(CasperClientConfiguration {
            signing_transport: crate::casper_client::multisig::SigningTransportConfig::Offline(
                file.join("sigs")
            ),
            ..account_client("http://localhost:1").configuration
        });
        std::fs::remove_file(&file).unwrap();
        let plan = multisig_plan(&[2], 1);
        let unsigned = client
            .new_transfer_transaction(
                Address::Account(AccountHash::new([2; 32])),
                U512::from(1),
                Timestamp::now(),
                TimeDiff::from_seconds(300)
            )
            .unwrap();
        let transaction = client.sign_transaction(unsigned, Some(&plan));
        match crate::utils::block_on(client.submit(transaction, Some(&plan), GasEntry::Transfer)) {
            Err(LivenetError::ExecutionError(message)) => {
                assert!(message.contains("weigh 1 of the 2"), "{message}");
                assert!(
                    message.contains("the signing transport is not available: Couldn't create"),
                    "{message}"
                );
            }
            other => panic!("unexpected {other:?}")
        }
    }
}
