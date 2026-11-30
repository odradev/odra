//! Contracts that use the contract environment directly, so the tests can check what a contract
//! sees on chain: the Casper wasm environment (`odra-casper-wasm-env`) under
//! `cargo odra test -b casper`, OdraVM otherwise.
use odra::casper_types::{bytesrepr::Bytes, RuntimeArgs, U512};
use odra::prelude::*;
use odra::CallDef;

/// Calls the environment on behalf of the tests.
#[odra::module]
pub struct EnvProbe;

#[odra::module]
impl EnvProbe {
    /// Returns the flag it was given: a one-byte argument.
    pub fn echo_flag(&self, flag: bool) -> bool {
        flag
    }

    /// Returns the block time the contract sees.
    pub fn block_time(&self) -> u64 {
        self.env().get_block_time()
    }

    /// Returns 32 pseudorandom bytes.
    pub fn random_bytes(&self) -> Bytes {
        self.env().pseudorandom_bytes(32).into()
    }

    /// Stores `value` under the named key `name`.
    pub fn set_named(&mut self, name: String, value: u32) {
        self.env().set_named_value(name, value);
    }

    /// Reads the named key `name`.
    pub fn get_named(&self, name: String) -> Option<u32> {
        self.env().get_named_value(name)
    }

    /// Stores `value` under `key` in the dictionary `dictionary`.
    pub fn set_entry(&mut self, dictionary: String, key: String, value: u32) {
        self.env()
            .set_dictionary_value(dictionary, key.as_bytes(), value);
    }

    /// Reads `key` of the dictionary `dictionary`.
    pub fn get_entry(&self, dictionary: String, key: String) -> Option<u32> {
        self.env().get_dictionary_value(dictionary, key.as_bytes())
    }

    /// Removes the dictionary `dictionary` from the named keys.
    pub fn drop_dictionary(&mut self, dictionary: String) {
        self.env().remove_dictionary(dictionary);
    }

    /// Accepts CSPR.
    #[odra(payable)]
    pub fn fund(&mut self) {}

    /// Does not accept CSPR.
    pub fn not_payable(&mut self) {}

    /// Accepts CSPR and returns the amount attached to this call.
    #[odra(payable)]
    pub fn attached(&mut self) -> U512 {
        self.env().attached_value()
    }

    /// Sends `amount` of the contract's CSPR to `to`.
    pub fn send(&mut self, to: Address, amount: U512) {
        self.env().transfer_tokens(&to, &amount);
    }

    /// Calls `entry_point` of `target` with no arguments and `amount` of its own CSPR attached.
    pub fn call_with_tokens(&mut self, target: Address, entry_point: String, amount: U512) {
        let call = CallDef::new(entry_point, true, RuntimeArgs::new()).with_amount(amount);
        self.env().call_contract::<()>(target, call);
    }
}

/// A contract deployed by its factory, which reports who calls it.
#[odra::module(factory=on)]
pub struct StackProbe {
    seen_by_init: Var<(Address, Vec<Address>)>
}

#[odra::module(factory=on)]
impl StackProbe {
    /// Records the caller and the call stack the constructor sees.
    pub fn init(&mut self) {
        self.seen_by_init
            .set((self.env().caller(), self.env().call_stack()));
    }

    /// Returns the caller and the call stack the constructor saw.
    pub fn seen_by_init(&self) -> (Address, Vec<Address>) {
        self.seen_by_init.get().unwrap_or_revert(self)
    }

    /// Returns the caller and the call stack this call sees.
    pub fn inspect(&self) -> (Address, Vec<Address>) {
        (self.env().caller(), self.env().call_stack())
    }
}

/// True when the tests run on CasperVM (`cargo odra test -b casper`). OdraVM does not model the
/// install config or the named keys of a contract, so the checks of those only run there.
#[cfg(test)]
fn on_casper_vm() -> bool {
    extern crate std;
    std::env::var("ODRA_BACKEND").as_deref() == Ok("casper")
}

/// Install and upgrade, as the installer in `odra_casper_wasm_env::host_functions` does them.
#[cfg(test)]
mod install_tests {
    use super::on_casper_vm;
    use crate::factory::counter::{TenCounterFactory, TenCounterHostRef};
    use crate::features::upgrade::{
        CounterV1, CounterV2, CounterV2UpgradeArgs, IncrementEvent, IncrementEventV2
    };
    use odra::casper_event_standard::{EventInstance, Schemas};
    use odra::casper_types::bytesrepr::FromBytes;
    use odra::casper_types::{runtime_args, RuntimeArgs};
    use odra::host::{Deployer, HostEnv, HostRef, InstallConfig, NoArgs, UpgradeConfig};
    use odra::prelude::*;
    use odra::CallDef;

    fn install_config(key: &str, allow_key_override: bool) -> InstallConfig {
        InstallConfig {
            package_named_key: String::from(key),
            is_upgradable: true,
            allow_key_override
        }
    }

    fn upgrade_config(key: &str, allow_key_override: bool) -> UpgradeConfig {
        UpgradeConfig {
            package_named_key: String::from(key),
            force_create_upgrade_group: false,
            allow_key_override
        }
    }

    fn named_string(env: &HostEnv, address: &Address, name: &str) -> String {
        let bytes = env.get_named_value(address, name).unwrap();
        String::from_bytes(&bytes).unwrap().0
    }

    #[test]
    fn install_refuses_a_taken_package_key_without_override() {
        if !on_casper_vm() {
            return;
        }
        let env = odra_test::env();
        CounterV1::deploy_with_cfg(&env, NoArgs, install_config("Taken", false));

        let second = CounterV1::try_deploy_with_cfg(&env, NoArgs, install_config("Taken", false));
        assert_eq!(
            second.err(),
            Some(ExecutionError::CannotOverrideKeys.into())
        );
        assert!(
            CounterV1::try_deploy_with_cfg(&env, NoArgs, install_config("Taken", true)).is_ok()
        );
    }

    #[test]
    fn upgrade_refuses_a_taken_package_key_without_override() {
        if !on_casper_vm() {
            return;
        }
        let env = odra_test::env();
        let counter = CounterV1::deploy_with_cfg(&env, NoArgs, install_config("First", true));
        CounterV1::deploy_with_cfg(&env, NoArgs, install_config("Second", true));

        let upgrade = |key: &str, allow_key_override: bool| {
            CounterV2::try_upgrade_with_cfg(
                &env,
                counter.address(),
                CounterV2UpgradeArgs { new_start: None },
                upgrade_config(key, allow_key_override)
            )
        };
        // The key of another contract is taken.
        assert_eq!(
            upgrade("Second", false).err(),
            Some(ExecutionError::CannotOverrideKeys.into())
        );
        // A new key is free, and the upgrade stores the package under it.
        assert!(upgrade("Third", false).is_ok());
        assert_eq!(
            upgrade("Third", false).err(),
            Some(ExecutionError::CannotOverrideKeys.into())
        );
        assert!(upgrade("Third", true).is_ok());
    }

    #[test]
    fn upgrade_migrates_the_event_and_contract_schemas() {
        if !on_casper_vm() {
            return;
        }
        let env = odra_test::env();
        let counter = CounterV1::deploy_with_cfg(&env, NoArgs, install_config("Counter", true));
        let schemas = |env: &HostEnv| {
            let bytes = env
                .get_named_value(&counter.address(), "__events_schema")
                .unwrap();
            Schemas::from_bytes(&bytes).unwrap().0
        };
        let installed = schemas(&env);
        assert!(installed
            .0
            .contains_key(&<IncrementEvent as EventInstance>::name()));
        assert!(!installed
            .0
            .contains_key(&<IncrementEventV2 as EventInstance>::name()));
        assert!(named_string(&env, &counter.address(), "__contract_schema")
            .contains("\"contract_name\":\"CounterV1\""));

        CounterV2::try_upgrade(
            &env,
            counter.address(),
            CounterV2UpgradeArgs { new_start: None }
        )
        .unwrap();

        let name = <IncrementEventV2 as EventInstance>::name();
        assert!(schemas(&env).0.contains_key(&name));
        assert!(named_string(&env, &counter.address(), "__contract_schema")
            .contains("\"contract_name\":\"CounterV2\""));
    }

    #[test]
    fn init_and_upgrade_cannot_be_called_after_install() {
        let env = odra_test::env();
        let counter = CounterV1::deploy_with_cfg(&env, NoArgs, install_config("Counter", true));
        let call_with = |entry_point: &str, args: RuntimeArgs| {
            env.raw_call_contract(
                counter.address(),
                CallDef::new(entry_point, true, args),
                false
            )
        };
        let call = |entry_point: &str| call_with(entry_point, RuntimeArgs::new());
        assert!(call("init").is_err());
        CounterV2::try_upgrade(
            &env,
            counter.address(),
            CounterV2UpgradeArgs { new_start: None }
        )
        .unwrap();
        assert!(call("upgrade").is_err());
        // The upgrader entry points refuse a call with valid arguments too.
        let schemas = runtime_args! { "schemas" => Schemas::new() };
        assert!(call_with("migrate_events", schemas).is_err());
        let schema = runtime_args! { "contract_schema" => String::from("{}") };
        assert!(call_with("migrate_contract_schema", schema).is_err());
        if on_casper_vm() {
            assert!(named_string(&env, &counter.address(), "__contract_schema")
                .contains("\"contract_name\":\"CounterV2\""));
        }
    }

    /// A factory installed and never upgraded can still upgrade its children: the installer
    /// gives it the `migrate_events` entry point the upgrade of a child calls.
    #[test]
    fn a_factory_upgrades_its_children_without_being_upgraded() {
        let env = odra_test::env();
        let mut factory = TenCounterFactory::deploy(&env, NoArgs);
        let (address, _) = factory.new_contract(String::from("Counter"), 2);

        factory.upgrade_child_contract(String::from("Counter"), 5);

        assert_eq!(TenCounterHostRef::new(address, env.clone()).value(), 5);
    }
}

/// What a contract reads from and writes to the Casper wasm environment.
#[cfg(test)]
mod probe_tests {
    use super::{on_casper_vm, EnvProbe, EnvProbeHostRef};
    use odra::casper_types::{RuntimeArgs, U512};
    use odra::host::{Deployer, HostEnv, HostRef, NoArgs};
    use odra::prelude::*;
    use odra::{CallDef, VmError};

    fn funded_probe(env: &HostEnv, amount: u64) -> EnvProbeHostRef {
        let probe = EnvProbe::deploy(env, NoArgs);
        probe.with_tokens(U512::from(amount)).fund();
        probe
    }

    #[test]
    fn one_byte_arguments_arrive() {
        let env = odra_test::env();
        let probe = EnvProbe::deploy(&env, NoArgs);
        assert!(probe.echo_flag(true));
        assert!(!probe.echo_flag(false));
    }

    #[test]
    fn a_missing_argument_is_reported_as_missing() {
        let env = odra_test::env();
        let probe = EnvProbe::deploy(&env, NoArgs);
        let result = env.raw_call_contract(
            probe.address(),
            CallDef::new("echo_flag", false, RuntimeArgs::new()),
            true
        );
        assert_eq!(result.err(), Some(ExecutionError::MissingArg.into()));
    }

    #[test]
    fn the_contract_sees_the_block_time() {
        let env = odra_test::env();
        let probe = EnvProbe::deploy(&env, NoArgs);
        env.advance_block_time(1234u64);
        assert_eq!(probe.block_time(), env.block_time());
        assert!(probe.block_time() >= 1234);
    }

    #[test]
    fn pseudorandom_bytes_differ_between_calls() {
        let env = odra_test::env();
        let probe = EnvProbe::deploy(&env, NoArgs);
        let first = probe.random_bytes();
        let second = probe.random_bytes();
        assert_eq!(first.len(), 32);
        assert_ne!(first, second);
    }

    #[test]
    fn named_keys_are_created_overwritten_and_read() {
        let env = odra_test::env();
        let mut probe = EnvProbe::deploy(&env, NoArgs);
        let name = || String::from("answer");
        assert_eq!(probe.get_named(name()), None);

        probe.set_named(name(), 1);
        assert_eq!(probe.get_named(name()), Some(1));
        probe.set_named(name(), 2);
        assert_eq!(probe.get_named(name()), Some(2));
        assert_eq!(probe.get_named(String::from("other")), None);
    }

    #[test]
    fn dictionaries_keep_their_entries_until_removed() {
        let env = odra_test::env();
        let mut probe = EnvProbe::deploy(&env, NoArgs);
        let dict = || String::from("dict");
        let key = |k: &str| String::from(k);
        assert_eq!(probe.get_entry(dict(), key("a")), None);

        probe.set_entry(dict(), key("a"), 1);
        probe.set_entry(dict(), key("b"), 2);
        assert_eq!(probe.get_entry(dict(), key("a")), Some(1));
        assert_eq!(probe.get_entry(dict(), key("b")), Some(2));
        assert_eq!(probe.get_entry(dict(), key("c")), None);

        probe.drop_dictionary(dict());
        assert_eq!(probe.get_entry(dict(), key("a")), None);
        probe.set_entry(dict(), key("c"), 3);
        assert_eq!(probe.get_entry(dict(), key("c")), Some(3));
        assert_eq!(probe.get_entry(dict(), key("b")), None);
    }

    /// Casper takes dictionary item keys of up to 128 bytes.
    #[test]
    fn dictionary_keys_up_to_128_bytes_are_accepted() {
        let env = odra_test::env();
        let mut probe = EnvProbe::deploy(&env, NoArgs);
        let longest = "k".repeat(128);
        probe.set_entry(String::from("dict"), longest.clone(), 7);
        assert_eq!(probe.get_entry(String::from("dict"), longest), Some(7));
        if !on_casper_vm() {
            return;
        }
        let too_long = "k".repeat(129);
        let expected = Some(OdraError::VmError(VmError::Other(String::from(
            "Casper ExecError: ApiError::DictionaryItemKeyTooLarge [36]"
        ))));
        assert_eq!(
            probe
                .try_set_entry(String::from("dict"), too_long.clone(), 7)
                .err(),
            expected
        );
        assert_eq!(
            probe.try_get_entry(String::from("dict"), too_long).err(),
            expected
        );
    }

    #[test]
    fn tokens_go_to_accounts_but_not_to_contracts() {
        let env = odra_test::env();
        let mut probe = funded_probe(&env, 100);
        let other = EnvProbe::deploy(&env, NoArgs);
        let account = env.get_account(1);
        let balance = env.balance_of(&account);

        probe.send(account, U512::from(30));
        assert_eq!(env.balance_of(&account), balance + U512::from(30));
        assert_eq!(env.balance_of(&probe), U512::from(70));
        if !on_casper_vm() {
            return;
        }
        assert_eq!(
            probe.try_send(other.address(), U512::from(30)).err(),
            Some(ExecutionError::TransferToContract.into())
        );
        assert_eq!(env.balance_of(&probe), U512::from(70));
    }

    /// A payable call that returns a value goes through the proxy caller, with or without
    /// tokens attached.
    #[test]
    fn a_payable_call_returns_what_was_attached() {
        let env = odra_test::env();
        let mut probe = EnvProbe::deploy(&env, NoArgs);
        assert_eq!(probe.attached(), U512::zero());
        assert_eq!(probe.with_tokens(U512::from(25)).attached(), U512::from(25));
        assert_eq!(probe.attached(), U512::zero());
        assert_eq!(env.balance_of(&probe), U512::from(25));
    }

    #[test]
    fn a_contract_attaches_tokens_to_a_payable_call() {
        let env = odra_test::env();
        let mut probe = funded_probe(&env, 100);
        let other = EnvProbe::deploy(&env, NoArgs);

        probe.call_with_tokens(other.address(), String::from("fund"), U512::from(40));
        probe.call_with_tokens(other.address(), String::from("fund"), U512::from(20));

        assert_eq!(env.balance_of(&probe), U512::from(40));
        assert_eq!(env.balance_of(&other), U512::from(60));
    }

    #[test]
    fn a_non_payable_call_with_tokens_reverts() {
        let env = odra_test::env();
        let mut probe = funded_probe(&env, 100);
        let other = EnvProbe::deploy(&env, NoArgs);

        let result = probe.try_call_with_tokens(
            other.address(),
            String::from("not_payable"),
            U512::from(40)
        );

        assert!(result.is_err());
        assert_eq!(env.balance_of(&probe), U512::from(100));
        assert_eq!(env.balance_of(&other), U512::zero());
    }
}

/// The caller and the call stack a contract deployed by a factory sees.
#[cfg(test)]
mod factory_tests {
    use super::{StackProbeFactory, StackProbeHostRef};
    use odra::host::{Deployer, HostRef, NoArgs};
    use odra::prelude::*;

    #[test]
    fn a_factory_child_sees_its_caller_not_the_factory() {
        let env = odra_test::env();
        let mut factory = StackProbeFactory::deploy(&env, NoArgs);
        let (address, _) = factory.new_contract(String::from("Probe"));
        let alice = env.get_account(1);
        env.set_caller(alice);

        let child = StackProbeHostRef::new(address, env.clone());
        assert_eq!(child.inspect(), (alice, vec![alice, address]));
    }

    /// The factory runs the constructor of its child, and the child sees the account that
    /// called the factory: the frame of the factory is left out of the call stack too.
    #[test]
    fn a_factory_child_constructor_sees_the_factory_caller() {
        let env = odra_test::env();
        let alice = env.get_account(1);
        env.set_caller(alice);
        let mut factory = StackProbeFactory::deploy(&env, NoArgs);
        let (address, _) = factory.new_contract(String::from("Probe"));

        let child = StackProbeHostRef::new(address, env.clone());
        assert_eq!(child.seen_by_init(), (alice, vec![alice, address]));
    }
}
