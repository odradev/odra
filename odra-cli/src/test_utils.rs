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
pub struct PairItem {
    pub x: u8
}

/// A struct with two list fields next to each other.
#[odra::odra_type]
pub struct Pair {
    pub left: Vec<PairItem>,
    pub right: Vec<PairItem>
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

/// Emitted by [`TestEmitter::note`].
#[odra::event]
pub struct Noted {
    pub value: u32
}

#[odra::odra_error]
pub enum EmitterError {
    Refused = 7
}

/// A contract with events and an error, for the tests of calls.
#[odra::module(events = [Noted], errors = EmitterError)]
pub struct TestEmitter;

#[odra::module]
impl TestEmitter {
    pub fn note(&mut self, value: u32) -> u32 {
        self.env().emit_event(Noted { value });
        value * 2
    }

    pub fn total(&self, values: Vec<u64>) -> u64 {
        values.iter().sum()
    }

    pub fn refuse(&mut self) {
        self.env().revert(EmitterError::Refused)
    }
}

/// A contract with a custom type in its storage only, a mapping and a documented entry point.
#[odra::module]
pub struct TestStore {
    status: Var<Status>,
    count: Var<u32>,
    scores: Mapping<String, u32>
}

#[odra::module]
impl TestStore {
    pub fn init(&mut self, count: u32) {
        self.count.set(count);
        self.scores.set(&"alice".to_string(), 7);
    }

    /// Sets the count.
    pub fn set_count(&mut self, count: u32) {
        self.count.set(count);
    }

    pub fn activate(&mut self) {
        self.status.set(Status::Active);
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

/// A memory-backed container with `data`.
pub fn container_with_data(data: ContractsData) -> DeployedContractsContainer {
    DeployedContractsContainer::with_data(data, MockContractStorage)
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

/// An OdraVM host that records the gas set and the `use_proxy` flag of every call, which OdraVM
/// itself ignores.
pub struct RecordingHost {
    inner: Rc<odra_vm::OdraVmHost>,
    /// Every `set_gas` value, in order.
    pub gas: RefCell<Vec<u64>>,
    /// The entry point and `use_proxy` of every contract call, in order.
    pub calls: RefCell<Vec<(String, bool)>>,
    /// The args of every contract call, in order.
    pub call_args: RefCell<Vec<RuntimeArgs>>,
    /// The contracts registered, in order.
    pub registered: RefCell<Vec<(Address, String)>>,
    /// The index of a contract call to fail with `VmError::Other("refused")`.
    pub fail_call: std::cell::Cell<Option<usize>>
}

impl RecordingHost {
    /// A fresh OdraVM host and the [`HostEnv`] on top of it.
    pub fn env() -> (Rc<RecordingHost>, HostEnv) {
        let host = Rc::new(RecordingHost {
            inner: odra_vm::OdraVmHost::new(odra_vm::OdraVm::new()),
            gas: RefCell::new(Vec::new()),
            calls: RefCell::new(Vec::new()),
            call_args: RefCell::new(Vec::new()),
            registered: RefCell::new(Vec::new()),
            fail_call: std::cell::Cell::new(None)
        });
        let env = HostEnv::new(host.clone());
        (host, env)
    }
}

impl HostContext for RecordingHost {
    fn set_caller(&self, caller: Address) {
        self.inner.set_caller(caller)
    }

    fn set_gas(&self, gas: u64) {
        self.gas.borrow_mut().push(gas);
        self.inner.set_gas(gas)
    }

    fn caller(&self) -> Address {
        self.inner.caller()
    }

    fn get_account(&self, index: usize) -> Address {
        self.inner.get_account(index)
    }

    fn get_validator(&self, index: usize) -> PublicKey {
        self.inner.get_validator(index)
    }

    fn remove_validator(&self, index: usize) {
        self.inner.remove_validator(index)
    }

    fn balance_of(&self, address: &Address) -> U512 {
        self.inner.balance_of(address)
    }

    fn advance_block_time(&self, time_diff: u64) {
        self.inner.advance_block_time(time_diff)
    }

    fn advance_with_auctions(&self, time_diff: u64) {
        self.inner.advance_with_auctions(time_diff)
    }

    fn auction_delay(&self) -> u64 {
        self.inner.auction_delay()
    }

    fn unbonding_delay(&self) -> u64 {
        self.inner.unbonding_delay()
    }

    fn delegated_amount(&self, delegator: Address, validator: PublicKey) -> U512 {
        self.inner.delegated_amount(delegator, validator)
    }

    fn block_time(&self) -> u64 {
        self.inner.block_time()
    }

    fn take_snapshot(&self) {
        self.inner.take_snapshot()
    }

    fn restore_snapshot(&self) {
        self.inner.restore_snapshot()
    }

    fn get_event(&self, contract_address: &Address, index: u32) -> Result<Bytes, EventError> {
        self.inner.get_event(contract_address, index)
    }

    fn get_native_event(
        &self,
        contract_address: &Address,
        index: u32
    ) -> Result<Bytes, EventError> {
        self.inner.get_native_event(contract_address, index)
    }

    fn get_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        self.inner.get_events_count(contract_address)
    }

    fn get_native_events_count(&self, contract_address: &Address) -> Result<u32, EventError> {
        self.inner.get_native_events_count(contract_address)
    }

    fn call_contract(
        &self,
        address: &Address,
        call_def: CallDef,
        use_proxy: bool
    ) -> OdraResult<Bytes> {
        self.calls
            .borrow_mut()
            .push((call_def.entry_point().to_string(), use_proxy));
        self.call_args.borrow_mut().push(call_def.args().clone());
        if self.fail_call.get() == Some(self.calls.borrow().len() - 1) {
            return Err(odra::prelude::OdraError::VmError(odra::VmError::Other(
                "refused".to_string()
            )));
        }
        self.inner.call_contract(address, call_def, use_proxy)
    }

    fn new_contract(
        &self,
        name: &str,
        init_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        self.inner
            .new_contract(name, init_args, entry_points_caller)
    }

    fn upgrade_contract(
        &self,
        name: &str,
        contract_to_upgrade: Address,
        upgrade_args: RuntimeArgs,
        entry_points_caller: EntryPointsCaller
    ) -> OdraResult<Address> {
        self.inner
            .upgrade_contract(name, contract_to_upgrade, upgrade_args, entry_points_caller)
    }

    fn register_contract(
        &self,
        address: Address,
        contract_name: String,
        entry_points_caller: EntryPointsCaller
    ) {
        self.registered
            .borrow_mut()
            .push((address, contract_name.clone()));
        self.inner
            .register_contract(address, contract_name, entry_points_caller)
    }

    fn has_contract(&self, address: &Address) -> bool {
        self.inner.has_contract(address)
    }

    fn take_child_contracts(&self) -> Vec<Address> {
        self.inner.take_child_contracts()
    }

    fn contract_env(&self) -> ContractEnv {
        self.inner.contract_env()
    }

    fn gas_report(&self) -> GasReport {
        self.inner.gas_report()
    }

    fn last_call_gas_cost(&self) -> u64 {
        self.inner.last_call_gas_cost()
    }

    fn sign_message(&self, message: &Bytes, address: &Address) -> Bytes {
        self.inner.sign_message(message, address)
    }

    fn public_key(&self, address: &Address) -> PublicKey {
        self.inner.public_key(address)
    }

    fn transfer(&self, to: Address, amount: U512) -> OdraResult<()> {
        self.inner.transfer(to, amount)
    }

    fn get_storage_value(&self, address: &Address, key: &[u8]) -> Option<Bytes> {
        self.inner.get_storage_value(address, key)
    }

    fn get_named_value(&self, address: &Address, name: &str) -> Option<Bytes> {
        self.inner.get_named_value(address, name)
    }

    fn get_dictionary_value(
        &self,
        address: &Address,
        dictionary_name: &str,
        key: &[u8]
    ) -> Option<Bytes> {
        self.inner
            .get_dictionary_value(address, dictionary_name, key)
    }
}
