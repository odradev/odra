#![allow(unused_variables)]
use odra::contract_def::HasIdent;
use odra::{
    casper_types::{
        bytesrepr::{Bytes, ToBytes},
        PublicKey, RuntimeArgs, U512
    },
    entry_point_callback::EntryPointsCaller,
    host::{HostContext, HostEnv},
    prelude::*,
    schema::{
        casper_contract_schema::{Access, Argument, Entrypoint, NamedCLType, Type},
        SchemaCustomTypes
    },
    CallDef, EventError, GasReport
};
use odra_schema::codec::CustomTypeSet;

use crate::{
    cmd::args::CommandArg,
    container::{ContractError, ContractStorage, ContractStorageSource, ContractsData},
    DeployedContractsContainer
};

pub fn mock_entry_point() -> Entrypoint {
    Entrypoint {
        name: "test".to_string(),
        description: None,
        is_mutable: false,
        is_payable: false,
        arguments: vec![
            Argument::new(
                "voucher",
                "",
                NamedCLType::Custom("PaymentVoucher".to_string())
            ),
            Argument::new(
                "signature",
                "",
                NamedCLType::List(Box::new(NamedCLType::U8))
            ),
        ],
        return_ty: Type(NamedCLType::Bool),
        is_contract_context: true,
        access: Access::Public
    }
}

pub fn mock_command_args() -> Vec<CommandArg> {
    vec![
        CommandArg::new("voucher.payment.buyer", "", NamedCLType::Key).required(),
        CommandArg::new("voucher.payment.payment_id", "", NamedCLType::String).required(),
        CommandArg::new("voucher.payment.amount", "", NamedCLType::U512).required(),
        CommandArg::new("voucher.names.label", "", NamedCLType::String)
            .required()
            .list(),
        CommandArg::new("voucher.names.owner", "", NamedCLType::Key)
            .required()
            .list(),
        CommandArg::new("voucher.names.token_expiration", "", NamedCLType::U64)
            .required()
            .list(),
        CommandArg::new("voucher.voucher_expiration", "", NamedCLType::U64).required(),
        CommandArg::new(
            "signature",
            "",
            NamedCLType::List(Box::new(NamedCLType::U8))
        )
        .required()
        .list(),
    ]
}

pub fn custom_types() -> CustomTypeSet {
    let mut types = CustomTypeSet::from_iter(PaymentVoucher::schema_types().into_iter().flatten());
    types.extend(NameTokenMetadata::schema_types().into_iter().flatten());
    types
}

#[odra::odra_type]
pub struct NameTokenMetadata {
    pub token_hash: String,
    pub expiration: u64,
    pub resolver: Option<Address>
}

#[odra::odra_type]
pub struct PaymentVoucher {
    pub payment: PaymentInfo,
    pub names: Vec<NameMintInfo>,
    pub voucher_expiration: u64
}

impl PaymentVoucher {
    pub fn new(payment: PaymentInfo, names: Vec<NameMintInfo>, voucher_expiration: u64) -> Self {
        Self {
            payment,
            names,
            voucher_expiration
        }
    }
}

#[odra::odra_type]
pub struct PaymentInfo {
    pub buyer: Address,
    pub payment_id: String,
    pub amount: U512
}

impl PaymentInfo {
    pub fn new(buyer: &str, payment_id: &str, amount: &str) -> Self {
        Self {
            buyer: buyer.parse().unwrap(),
            payment_id: payment_id.to_string(),
            amount: U512::from_dec_str(amount).unwrap()
        }
    }
}

#[odra::odra_type]
pub struct NameMintInfo {
    pub label: String,
    pub owner: Address,
    pub token_expiration: u64
}

impl NameMintInfo {
    pub fn new(label: &str, owner: &str, token_expiration: u64) -> Self {
        Self {
            label: label.to_string(),
            owner: owner.parse().unwrap(),
            token_expiration
        }
    }
}

#[odra::odra_type]
pub enum Status {
    Active,
    Paused,
    Terminated
}

#[odra::module]
pub struct TestContract;

#[odra::module]
impl TestContract {
    pub fn add(&self, x: u64, y: u64) -> u64 {
        x + y
    }

    pub fn echo(&self, message: String) -> String {
        message
    }

    pub fn mutable(&mut self) {}

    pub fn upgrade(&mut self, version: u32) {}

    pub fn set_status(&mut self, status: Status) {}

    #[allow(clippy::too_many_arguments)]
    pub fn various_args(
        &self,
        a: Address,
        b: Option<Address>,
        c: Vec<String>,
        d: Result<u64, String>,
        e: Result<u64, String>,
        f: (String,),
        g: (String, String),
        h: (String, String, String),
        i: BTreeMap<String, u64>,
        j: Bytes
    ) -> Vec<u8> {
        (a, b, c, d, e).to_bytes().unwrap_or_revert(self)
    }

    #[odra(payable)]
    pub fn deposit(&mut self) {}

    #[odra(offchain)]
    pub fn sum_of(&self, values: Vec<u64>) -> u64 {
        values.iter().sum()
    }
}

#[odra::module(factory = on)]
pub struct TestCounter {
    value: Var<u32>
}

#[odra::module(factory = on)]
impl TestCounter {
    pub fn init(&mut self, value: u32) {
        self.value.set(value);
    }

    pub fn upgrade(&mut self, new_value: u32) {
        self.value.set(new_value);
    }
}

struct DummyHostCtx;

impl HostContext for DummyHostCtx {
    #[doc = " Sets the caller address for the current contract execution."]
    fn set_caller(&self, caller: Address) {
        todo!()
    }

    #[doc = " Sets the gas limit for the current contract execution."]
    fn set_gas(&self, gas: u64) {}

    #[doc = " Returns the caller address for the current contract execution."]
    fn caller(&self) -> Address {
        todo!()
    }

    #[doc = " Returns the account address at the specified index."]
    fn get_account(&self, index: usize) -> Address {
        todo!()
    }

    #[doc = " Returns the validator public key."]
    fn get_validator(&self, index: usize) -> PublicKey {
        todo!()
    }

    #[doc = " The validator at the given index will withdraw all funds and be removed from the validator set."]
    fn remove_validator(&self, index: usize) {
        todo!()
    }

    #[doc = " Returns the CSPR balance of the specified address."]
    fn get_storage_value(&self, address: &Address, key: &[u8]) -> Option<Bytes> {
        None
    }

    fn get_named_value(&self, address: &Address, name: &str) -> Option<Bytes> {
        None
    }

    fn get_dictionary_value(
        &self,
        address: &Address,
        dictionary_name: &str,
        key: &[u8]
    ) -> Option<Bytes> {
        None
    }

    fn balance_of(&self, address: &Address) -> U512 {
        todo!()
    }

    #[doc = " Advances the block time by the specified time difference."]
    fn advance_block_time(&self, time_diff: u64) {
        todo!()
    }

    #[doc = " Advances the block time by the specified time difference and processes auctions."]
    fn advance_with_auctions(&self, time_diff: u64) {
        todo!()
    }

    #[doc = " Time between auctions in milliseconds."]
    fn auction_delay(&self) -> u64 {
        todo!()
    }

    #[doc = " Time for the funds to be transferred back to the delegator after undelegation in milliseconds."]
    fn unbonding_delay(&self) -> u64 {
        todo!()
    }

    #[doc = " Returns the delegated amount for the specified delegator and validator."]
    fn delegated_amount(&self, delegator: Address, validator: PublicKey) -> U512 {
        todo!()
    }

    #[doc = " Returns the current block time."]
    fn block_time(&self) -> u64 {
        todo!()
    }

    fn take_snapshot(&self) {
        todo!()
    }

    fn restore_snapshot(&self) {
        todo!()
    }

    #[doc = " Returns the event bytes for the specified contract address and index."]
    fn get_event(&self, contract_address: &Address, index: u32) -> Result<Bytes, EventError> {
        todo!()
    }

    #[doc = " Returns the native event bytes for the specified contract address and index."]
    fn get_native_event(
        &self,
        contract_address: &Address,
        index: u32
    ) -> Result<Bytes, EventError> {
        todo!()
    }

    #[doc = " Returns the number of emitted events for the specified contract address."]
    fn get_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        todo!()
    }

    #[doc = " Returns the number of emitted native events for the specified contract address."]
    fn get_native_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        todo!()
    }

    #[doc = " Calls a contract at the specified address with the given call definition."]
    fn call_contract(
        &self,
        address: &Address,
        call_def: CallDef,
        use_proxy: bool
    ) -> OdraResult<Bytes> {
        todo!()
    }

    #[doc = " Creates a new contract with the specified name, initialization arguments, and entry points caller."]
    fn new_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        todo!()
    }

    fn upgrade_contract(
        &self,
        name: &str,
        contract_to_upgrade: Address,
        upgrade_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        todo!()
    }

    #[doc = " Registers an existing contract with the specified address, name, and entry points caller."]
    fn register_contract(
        &self,
        address: Address,
        contract_name: String,
        entry_points_caller: EntryPointsCaller
    ) {
        todo!()
    }

    #[doc = " Returns the contract environment."]
    fn contract_env(&self) -> ContractEnv {
        todo!()
    }

    #[doc = " Returns the gas report for the current contract execution."]
    fn gas_report(&self) -> GasReport {
        todo!()
    }

    #[doc = " Returns the gas cost of the last contract call."]
    fn last_call_gas_cost(&self) -> u64 {
        todo!()
    }

    #[doc = " Signs the specified message with the given address and returns the signature."]
    fn sign_message(&self, message: &Bytes, address: &Address) -> Bytes {
        todo!()
    }

    #[doc = " Returns the public key associated with the specified address."]
    fn public_key(&self, address: &Address) -> PublicKey {
        todo!()
    }

    #[doc = " Transfers the specified amount of CSPR from the current caller to the specified address."]
    fn transfer(&self, to: Address, amount: U512) -> OdraResult<()> {
        todo!()
    }
}

pub fn mock_host_env() -> HostEnv {
    HostEnv::new(Rc::new(DummyHostCtx))
}

struct MockContractStorage;

impl ContractStorage for MockContractStorage {
    fn read(&self) -> Result<ContractsData, ContractError> {
        Ok(ContractsData::default())
    }

    fn write(&mut self, data: &ContractsData) -> Result<(), ContractError> {
        Ok(())
    }

    fn backup(&self) -> Result<(), ContractError> {
        Ok(())
    }

    fn source(&self) -> ContractStorageSource {
        ContractStorageSource::Memory
    }
}

pub fn mock_contracts_container() -> DeployedContractsContainer {
    DeployedContractsContainer::instance(MockContractStorage)
}

/// A memory-backed container with the contract `T` deployed at `address`, under `package_name`
/// or its ident.
pub fn contracts_container_with<T: HasIdent>(
    address: Address,
    package_name: Option<String>
) -> DeployedContractsContainer {
    let mut data = ContractsData::default();
    data.add_contract::<T>(address, package_name).unwrap();
    DeployedContractsContainer::with_data(data, MockContractStorage)
}

/// Set in a child started by [`stdout_of`] to the name of the test it runs.
const STDOUT_CHILD: &str = "__ODRA_CLI_STDOUT_CHILD";

/// What `print` writes to stdout, for tests of `pretty_print` and the commands' output.
///
/// The commands print with `println!`, which the test harness captures where a test cannot read
/// it. So the test runs again in a child process, alone and with `--nocapture`: there `print`
/// runs and this returns `None`, so the test passes; in the parent this returns the child's
/// stdout. Call it with `module_path!()` and the name of the calling test:
///
/// ```ignore
/// let Some(out) = stdout_of(module_path!(), "my_test", || report.pretty_print()) else {
///     return;
/// };
/// ```
pub fn stdout_of(module: &str, test: &str, print: impl FnOnce()) -> Option<String> {
    let module = module.split_once("::").map(|(_, rest)| rest).unwrap_or("");
    let name = format!("{module}::{test}");
    if std::env::var(STDOUT_CHILD).as_deref() == Ok(name.as_str()) {
        print();
        return None;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([name.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(STDOUT_CHILD, &name)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "the child running {name} failed or did not find it:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Some(stdout)
}
