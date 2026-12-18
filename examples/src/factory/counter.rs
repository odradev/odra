use odra::prelude::*;

#[odra::module(factory=on)]
pub struct Counter {
    /// The initial value for the counter.
    value: Var<u32>
}

#[odra::module(factory=on)]
impl Counter {
    pub fn init(&mut self, value: u32) {
        self.value.set(value);
    }

    pub fn increment(&mut self) {
        self.value.set(self.value.get_or_default() + 1);
    }

    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }
}

#[odra::module(factory=on)]
pub struct BetterCounter {
    /// The initial value for the counter.
    value: Var<u32>
}

#[odra::module(factory=on)]
impl BetterCounter {
    pub fn init(&mut self, value: u32) {
        self.value.set(value);
    }

    pub fn increment(&mut self) {
        self.value.set(self.value.get_or_default() + 1);
    }

    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }

    pub fn upgrade(&mut self, new_value: u32) {
        self.value.set(new_value);
    }
}

/// Errors of [TenCounter].
#[odra::odra_error]
pub enum CounterError {
    /// A counter cannot start from zero.
    ZeroValue = 1
}

#[odra::module(factory=on, errors = CounterError)]
pub struct TenCounter {
    /// The initial value for the counter.
    value: Var<u32>
}

#[odra::module(factory=on)]
impl TenCounter {
    pub fn init(&mut self, value: u32) {
        self.set_value(value);
    }

    pub fn increment(&mut self) {
        self.value.set(self.value.get_or_default() + 10);
    }

    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }

    pub fn upgrade(&mut self, new_value: u32) {
        self.set_value(new_value);
    }

    fn set_value(&mut self, value: u32) {
        if value == 0 {
            self.env().revert(CounterError::ZeroValue)
        }
        self.value.set(value);
    }
}

#[cfg(test)]
mod tests {
    use odra::{
        host::{Deployer, HostRef, InstallConfig, NoArgs},
        prelude::*,
        VmError
    };

    use crate::factory::counter::{
        BetterCounterFactory, BetterCounterUpgradeArgs, CounterError, TenCounterFactory,
        TenCounterFactoryContractDeployed, TenCounterHostRef
    };

    use super::{
        Counter, CounterFactory, CounterFactoryContractDeployed, CounterHostRef, CounterInitArgs
    };

    #[test]
    fn test_standalone_module() {
        let env = odra_test::env();
        let mut counter_ref = Counter::deploy(&env, CounterInitArgs { value: 1 });
        assert_eq!(counter_ref.value(), 1);
        counter_ref.increment();
        assert_eq!(counter_ref.value(), 2);
    }

    #[test]
    fn test_factory() {
        let env = odra_test::env();
        // Deploy the factory contract
        let mut factory_ref = CounterFactory::deploy(&env, NoArgs);
        // Use the factory to deploy a new Counter contract with initial value 10
        let (address, _access_uref) = factory_ref.new_contract(String::from("Counter"), 10);
        assert!(env.emitted_event(
            &factory_ref,
            CounterFactoryContractDeployed {
                contract_address: address,
                contract_name: String::from("Counter")
            }
        ));
        // The host finds the child by its name, as odra-cli `child` does.
        assert_eq!(
            env.child_address(&factory_ref.address(), "Counter"),
            Some(address)
        );
        // Interact with the newly deployed Counter contract
        let mut counter_ref = CounterHostRef::new(address, env);
        // Increment the counter
        counter_ref.increment();
        // The value should now be 11
        assert_eq!(counter_ref.value(), 11);
    }

    #[test]
    fn test_factory_upgrade_works() {
        let env = odra_test::env();
        // Deploy the factory contract
        let mut factory = CounterFactory::deploy_with_cfg(
            &env,
            NoArgs,
            InstallConfig::upgradable::<CounterFactory>()
        );
        let (ten_address, _) = factory.new_contract(String::from("FromTen"), 10);
        let (two_address, _) = factory.new_contract(String::from("FromTwo"), 2);
        let (three_address, _) = factory.new_contract(String::from("FromThree"), 3);
        let (hundred_address, _) = factory.new_contract(String::from("FromHundred"), 100);

        // Upgrade the factory contract
        let result = BetterCounterFactory::try_upgrade(&env, factory.address(), NoArgs);
        assert!(result.is_ok());

        let mut factory = result.unwrap();
        factory.upgrade_child_contract(String::from("FromTen"), 122);
        factory.upgrade_child_contract(String::from("FromTwo"), 11);

        let args = vec![
            ("FromTwo".to_string(), 42u32),
            ("FromThree".to_string(), 42u32),
            ("FromHundred".to_string(), 1000u32),
        ]
        .into_iter()
        .map(|(contract_name, new_value)| (contract_name, BetterCounterUpgradeArgs { new_value }))
        .collect::<BTreeMap<_, _>>();

        factory.batch_upgrade_child_contract(args);

        assert_eq!(CounterHostRef::new(ten_address, env.clone()).value(), 122);
        assert_eq!(CounterHostRef::new(two_address, env.clone()).value(), 42);
        assert_eq!(CounterHostRef::new(three_address, env.clone()).value(), 42);
        assert_eq!(
            CounterHostRef::new(hundred_address, env.clone()).value(),
            1000
        );
    }

    #[test]
    fn test_factory_upgrade_fails_for_unauthorized_caller() {
        let env = odra_test::env();
        // Deploy the factory contract
        let mut factory = CounterFactory::deploy_with_cfg(
            &env,
            NoArgs,
            InstallConfig::upgradable::<CounterFactory>()
        );
        let (address, _) = factory.new_contract(String::from("FromTen"), 10);

        // Upgrade the factory contract
        let result = BetterCounterFactory::try_upgrade(&env, factory.address(), NoArgs);
        assert!(result.is_ok());

        let mut factory = result.unwrap();
        // Change caller to unauthorized account
        let unauthorized_account = env.get_account(11);
        env.set_caller(unauthorized_account);
        let upgrade_result = factory.try_upgrade_child_contract(String::from("FromTen"), 122);
        assert_eq!(
            upgrade_result,
            Err(OdraError::VmError(VmError::InvalidContext))
        );

        // Ensure the value has not changed
        assert_eq!(CounterHostRef::new(address, env.clone()).value(), 10);

        let args = vec![
            ("FromTwo".to_string(), 42u32),
            ("FromThree".to_string(), 42u32),
            ("FromHundred".to_string(), 1000u32),
        ]
        .into_iter()
        .map(|(contract_name, new_value)| (contract_name, BetterCounterUpgradeArgs { new_value }))
        .collect::<BTreeMap<_, _>>();
        let upgrade_result = factory.try_batch_upgrade_child_contract(args);

        assert_eq!(
            upgrade_result,
            Err(OdraError::VmError(VmError::InvalidContext))
        );
    }

    #[test]
    fn test_factory_upgrade_fails_for_invalid_arg() {
        let env = odra_test::env();
        // Deploy the factory contract
        let mut factory = CounterFactory::deploy_with_cfg(
            &env,
            NoArgs,
            InstallConfig::upgradable::<CounterFactory>()
        );
        let _ = factory.new_contract(String::from("FromTen"), 10);
        let _ = factory.new_contract(String::from("FromTwo"), 2);
        let _ = factory.new_contract(String::from("FromThree"), 3);
        let _ = factory.new_contract(String::from("FromHundred"), 100);

        // Upgrade the factory contract
        let result = BetterCounterFactory::try_upgrade(&env, factory.address(), NoArgs);
        assert!(result.is_ok());

        let mut factory = result.unwrap();

        let args = vec![("FromTwo".to_string(), 42u32)]
            .into_iter()
            .map(|(contract_name, _)| (contract_name, NoArgs))
            .collect::<BTreeMap<_, _>>();
        let upgrade_result = factory.try_batch_upgrade_child_contract(args);
        assert_eq!(
            upgrade_result,
            Err(OdraError::ExecutionError(ExecutionError::MissingArg))
        );
    }

    #[test]
    fn test_reverted_child_upgrade_keeps_the_old_code() {
        let env = odra_test::env();
        let mut factory = CounterFactory::deploy_with_cfg(
            &env,
            NoArgs,
            InstallConfig::upgradable::<CounterFactory>()
        );
        let (address, _) = factory.new_contract(String::from("Counter"), 1);
        let mut factory = TenCounterFactory::try_upgrade(&env, factory.address(), NoArgs).unwrap();

        let result = factory.try_upgrade_child_contract(String::from("Counter"), 0);
        assert_eq!(result, Err(CounterError::ZeroValue.into()));

        // Still a `Counter`: it counts in ones.
        let mut counter = CounterHostRef::new(address, env.clone());
        counter.increment();
        assert_eq!(counter.value(), 2);

        factory.upgrade_child_contract(String::from("Counter"), 5);
        let mut counter = TenCounterHostRef::new(address, env.clone());
        counter.increment();
        assert_eq!(counter.value(), 15);
    }

    #[test]
    fn test_reverted_child_init_deploys_nothing() {
        let env = odra_test::env();
        let mut factory = TenCounterFactory::deploy(&env, NoArgs);

        let result = factory.try_new_contract(String::from("Counter"), 0);
        assert_eq!(result, Err(CounterError::ZeroValue.into()));

        // The name is still free.
        let (address, _) = factory.new_contract(String::from("Counter"), 3);
        assert!(factory
            .last_call()
            .emitted_event(TenCounterFactoryContractDeployed {
                contract_address: address,
                contract_name: String::from("Counter")
            }));
        let mut counter = TenCounterHostRef::new(address, env.clone());
        counter.increment();
        assert_eq!(counter.value(), 13);
        assert_ne!(address, factory.address());
    }

    /// A child name is never reused: not by another account, not by the creator, not through
    /// raw `odra_cfg_*` arguments, and not when it names a key of the factory itself.
    #[test]
    fn test_factory_refuses_taken_and_reserved_child_names() {
        use odra::casper_types::{runtime_args, URef};
        use odra::prelude::ExecutionError;
        use odra::CallDef;

        let env = odra_test::env();
        let (alice, bob) = (env.get_account(0), env.get_account(1));
        let mut factory = CounterFactory::deploy_with_cfg(
            &env,
            NoArgs,
            InstallConfig::upgradable::<CounterFactory>()
        );
        let (alices, _) = factory.new_contract(String::from("x"), 1);

        let taken = Err(ExecutionError::CannotOverrideKeys.into());
        env.set_caller(bob);
        assert_eq!(
            factory.try_new_contract(String::from("x"), 2).map(|r| r.0),
            taken
        );
        for name in [
            "state",
            "__events",
            "__anything",
            "x_access_token",
            "y_access_token",
            ""
        ] {
            assert_eq!(
                factory.try_new_contract(String::from(name), 2).map(|r| r.0),
                taken,
                "name {name:?}"
            );
        }
        // Raw arguments that ask for an override are ignored.
        let raw = |name: &str, key: &str| {
            CallDef::new(
                "new_contract",
                true,
                runtime_args! {
                    "contract_name" => name.to_string(),
                    "value" => 2u32,
                    "odra_cfg_is_upgradable" => true,
                    "odra_cfg_is_upgrade" => false,
                    "odra_cfg_allow_key_override" => true,
                    "odra_cfg_package_hash_key_name" => key.to_string()
                }
            )
        };
        assert_eq!(
            env.call_contract::<(Address, URef)>(factory.address(), raw("x", "x"))
                .map(|r| r.0),
            taken
        );
        // The key is the name, whatever `odra_cfg_package_hash_key_name` says.
        let (bobs, _) = env
            .call_contract::<(Address, URef)>(factory.address(), raw("bobs", "x"))
            .unwrap();
        env.set_caller(alice);
        assert_eq!(
            factory.try_new_contract(String::from("x"), 3).map(|r| r.0),
            taken
        );

        // The name still points to Alice's child.
        let mut factory =
            BetterCounterFactory::try_upgrade(&env, factory.address(), NoArgs).unwrap();
        factory.upgrade_child_contract(String::from("x"), 42);
        assert_eq!(CounterHostRef::new(alices, env.clone()).value(), 42);
        assert_eq!(CounterHostRef::new(bobs, env.clone()).value(), 2);
        factory.upgrade_child_contract(String::from("bobs"), 7);
        assert_eq!(CounterHostRef::new(bobs, env.clone()).value(), 7);
    }
}
