//! A factory with its own logic (variant B): `ChildCounterFactory` deploys `ChildCounter`s
//! with [Children](odra::factory::Children), checks access with `Ownable` and validates the
//! arguments itself.
use odra::factory::Children;
use odra::prelude::*;
use odra::ContractRef;
use odra_modules::access::Ownable;

#[odra::odra_error]
pub enum ChildCounterError {
    NotOwner = 1,
    NotFactory = 2,
    StartTooBig = 3,
    Unlucky = 4
}

/// The child: its code is in `ChildCounterFactory`'s wasm.
#[odra::module(factory = ChildCounterFactory, errors = ChildCounterError)]
pub struct ChildCounter {
    factory: Var<Address>,
    owner: Var<Address>,
    value: Var<u32>
}

#[odra::module(factory = ChildCounterFactory)]
impl ChildCounter {
    pub fn init(&mut self, owner: Address, start: u32) {
        if start == 13 {
            self.env().revert(ChildCounterError::Unlucky);
        }
        self.factory.set(self.env().caller()); // the factory installs the counter
        self.owner.set(owner);
        self.value.set(start);
    }

    pub fn upgrade(&mut self, bonus: u32) {
        if Some(self.env().caller()) != self.factory.get() {
            self.env().revert(ChildCounterError::NotFactory);
        }
        self.value.add(bonus);
    }

    pub fn increment(&mut self) {
        if Some(self.env().caller()) != self.owner.get() {
            self.env().revert(ChildCounterError::NotOwner);
        }
        self.value.add(1);
    }

    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }

    pub fn get_factory(&self) -> Option<Address> {
        self.factory.get()
    }
}

#[odra::module(factory_of = ChildCounter, errors = ChildCounterError)]
pub struct ChildCounterFactory {
    counters: SubModule<Children<ChildCounter>>,
    ownable: SubModule<Ownable>,
    max_start: Var<u32>
}

#[odra::module(factory_of = ChildCounter)]
impl ChildCounterFactory {
    pub fn init(&mut self, max_start: u32) {
        let caller = self.env().caller();
        self.ownable.init(caller);
        self.max_start.set(max_start);
    }

    pub fn upgrade(&mut self, max_start: u32) {
        self.max_start.set(max_start);
    }

    /// Anyone opens a counter under a free name and owns it.
    pub fn create_counter(&mut self, name: String, start: u32) -> Address {
        if start > self.max_start.get_or_default() {
            self.env().revert(ChildCounterError::StartTooBig);
        }
        let owner = self.env().caller();
        self.counters
            .deploy(&name, ChildCounterInitArgs { owner, start })
    }

    pub fn counter(&self, name: String) -> Option<Address> {
        self.counters.get(&name)
    }

    pub fn set_max_start(&mut self, max_start: u32) {
        self.ownable.assert_owner(&self.env().caller());
        self.max_start.set(max_start);
    }

    delegate! {
        to self.counters { fn len(&self) -> u32; fn is_empty(&self) -> bool; }
        to self.ownable { fn get_owner(&self) -> Address; }
    }
}

/// The next version of the child: the same storage, a different `upgrade`.
#[odra::module(factory = ChildCounterFactoryV2, errors = ChildCounterError)]
pub struct ChildCounterV2 {
    factory: Var<Address>,
    owner: Var<Address>,
    value: Var<u32>
}

#[odra::module(factory = ChildCounterFactoryV2)]
impl ChildCounterV2 {
    pub fn init(&mut self, owner: Address, start: u32) {
        self.factory.set(self.env().caller());
        self.owner.set(owner);
        self.value.set(start);
    }

    pub fn upgrade(&mut self, bonus: u32) {
        if Some(self.env().caller()) != self.factory.get() {
            self.env().revert(ChildCounterError::NotFactory);
        }
        self.value.add(bonus * 2);
    }

    pub fn increment(&mut self) {
        if Some(self.env().caller()) != self.owner.get() {
            self.env().revert(ChildCounterError::NotOwner);
        }
        self.value.add(1);
    }

    pub fn value(&self) -> u32 {
        self.value.get_or_default()
    }

    pub fn get_factory(&self) -> Option<Address> {
        self.factory.get()
    }

    /// New in V2.
    pub fn double(&mut self) {
        if Some(self.env().caller()) != self.owner.get() {
            self.env().revert(ChildCounterError::NotOwner);
        }
        self.value.set(self.value.get_or_default() * 2);
    }
}

#[odra::module(factory_of = ChildCounterV2, errors = ChildCounterError)]
pub struct ChildCounterFactoryV2 {
    counters: SubModule<Children<ChildCounterV2>>, // the same mapping as in V1
    ownable: SubModule<Ownable>,
    max_start: Var<u32>
}

#[odra::module(factory_of = ChildCounterV2)]
impl ChildCounterFactoryV2 {
    pub fn init(&mut self, max_start: u32) {
        let caller = self.env().caller();
        self.ownable.init(caller);
        self.max_start.set(max_start);
    }

    pub fn upgrade(&mut self, max_start: u32) {
        self.max_start.set(max_start);
    }

    pub fn create_counter(&mut self, name: String, start: u32) -> Address {
        if start > self.max_start.get_or_default() {
            self.env().revert(ChildCounterError::StartTooBig);
        }
        let owner = self.env().caller();
        self.counters
            .deploy(&name, ChildCounterV2InitArgs { owner, start })
    }

    pub fn counter(&self, name: String) -> Option<Address> {
        self.counters.get(&name)
    }

    pub fn set_max_start(&mut self, max_start: u32) {
        self.ownable.assert_owner(&self.env().caller());
        self.max_start.set(max_start);
    }

    /// Owner only; in batches if there are many counters.
    pub fn upgrade_counters(&mut self, names: Vec<String>, bonus: u32) {
        self.ownable.assert_owner(&self.env().caller());
        for name in names {
            self.counters
                .upgrade(&name, ChildCounterV2UpgradeArgs { bonus });
        }
    }

    delegate! {
        to self.counters { fn len(&self) -> u32; fn is_empty(&self) -> bool; }
        to self.ownable { fn get_owner(&self) -> Address; }
    }
}

/// Another contract creating counters through the factory.
#[odra::module]
pub struct ChildCounterArcade {
    factory: Var<Address>
}

#[odra::module]
impl ChildCounterArcade {
    pub fn init(&mut self, factory: Address) {
        self.factory.set(factory);
    }

    /// The arcade becomes the owner of the counter it opens.
    pub fn open(&mut self, name: String) -> Address {
        let factory = self.factory.get_or_revert_with(ExecutionError::MissingArg);
        let counter =
            ChildCounterFactoryContractRef::new(self.env(), factory).create_counter(name, 0);
        ChildCounterContractRef::new(self.env(), counter).increment();
        counter
    }
}

/// A child whose factory has no `init` and no `upgrade` of its own.
#[odra::module(factory = TicketBooth)]
pub struct Ticket {
    holder: Var<Address>,
    reissued: Var<u32>
}

#[odra::module(factory = TicketBooth)]
impl Ticket {
    pub fn init(&mut self, holder: Address) {
        self.holder.set(holder);
    }

    pub fn upgrade(&mut self) {
        self.reissued.add(1);
    }

    pub fn holder(&self) -> Option<Address> {
        self.holder.get()
    }

    pub fn reissued(&self) -> u32 {
        self.reissued.get_or_default()
    }
}

/// A factory without `init` and `upgrade`: its wasm still has the `init` and `upgrade` its
/// tickets run.
#[odra::module(factory_of = Ticket)]
pub struct TicketBooth {
    tickets: SubModule<Children<Ticket>>
}

#[odra::module(factory_of = Ticket)]
impl TicketBooth {
    pub fn issue(&mut self, name: String) -> Address {
        let holder = self.env().caller();
        self.tickets.deploy(&name, TicketInitArgs { holder })
    }

    pub fn reissue(&mut self, name: String) -> Address {
        self.tickets.upgrade(&name, odra::host::NoArgs)
    }

    delegate! {
        to self.tickets { fn len(&self) -> u32; fn is_empty(&self) -> bool; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use odra::factory::ChildDeployed;
    use odra::host::{Deployer, HostRef, InstallConfig, NoArgs};
    use odra_modules::access::errors::Error as AccessError;

    #[test]
    fn counter_factory() {
        let env = odra_test::env();
        let (alice, bob) = (env.get_account(1), env.get_account(2));
        let mut factory =
            ChildCounterFactory::deploy(&env, ChildCounterFactoryInitArgs { max_start: 100 });

        env.set_caller(alice);
        let address = factory.create_counter(String::from("alice"), 10);
        assert!(env.emitted_event(
            &factory,
            ChildDeployed {
                kind: String::from("ChildCounter"),
                name: String::from("alice"),
                address
            }
        ));
        assert_eq!(factory.counter(String::from("alice")), Some(address));
        assert_eq!(factory.len(), 1);
        // The host finds the child by its name without calling the factory (odra-cli `child`).
        assert_eq!(
            env.child_address(&factory.address(), "alice"),
            Some(address)
        );
        assert_eq!(env.child_address(&factory.address(), "bob"), None);
        assert_eq!(env.child_address(&alice, "alice"), None);

        let mut counter = ChildCounterHostRef::new(address, env.clone());
        // The child's init saw the factory as its caller.
        assert_eq!(counter.get_factory(), Some(factory.address()));
        counter.increment();
        assert_eq!(counter.value(), 11);

        env.set_caller(bob);
        assert_eq!(
            counter.try_increment(),
            Err(ChildCounterError::NotOwner.into())
        );
        assert_eq!(
            factory.try_create_counter(String::from("alice"), 1),
            Err(ExecutionError::ChildNameTaken.into())
        );
        assert_eq!(
            factory.try_create_counter(String::from("bob"), 101),
            Err(ChildCounterError::StartTooBig.into())
        );
        assert_eq!(
            factory.try_set_max_start(1000),
            Err(AccessError::CallerNotTheOwner.into())
        );
    }

    #[test]
    fn reverted_child_init_deploys_nothing() {
        let env = odra_test::env();
        let mut factory =
            ChildCounterFactory::deploy(&env, ChildCounterFactoryInitArgs { max_start: 100 });
        assert_eq!(
            factory.try_create_counter(String::from("x"), 13),
            Err(ChildCounterError::Unlucky.into())
        );
        assert_eq!(factory.counter(String::from("x")), None);
        assert_eq!(factory.len(), 0);
        // The name is free.
        let address = factory.create_counter(String::from("x"), 12);
        assert_eq!(factory.counter(String::from("x")), Some(address));
    }

    #[test]
    fn counters_migrate() {
        let env = odra_test::env();
        let mut factory = ChildCounterFactory::deploy_with_cfg(
            &env,
            ChildCounterFactoryInitArgs { max_start: 100 },
            InstallConfig::upgradable::<ChildCounterFactory>()
        );
        let address = factory.create_counter(String::from("a"), 10);
        let other = factory.create_counter(String::from("b"), 20);

        // New wasm for the factory (and so for its counters); the factory's own upgrade runs.
        let mut factory = ChildCounterFactoryV2::try_upgrade(
            &env,
            factory.address(),
            ChildCounterFactoryV2UpgradeArgs { max_start: 50 }
        )
        .unwrap();
        assert_eq!(
            factory.try_create_counter(String::from("c"), 60),
            Err(ChildCounterError::StartTooBig.into())
        );
        // The counters are still V1.
        assert_eq!(ChildCounterHostRef::new(address, env.clone()).value(), 10);

        // Then the counters themselves: V2's upgrade adds twice the bonus.
        factory.upgrade_counters(vec![String::from("a")], 5);
        let mut counter = ChildCounterV2HostRef::new(address, env.clone());
        assert_eq!(counter.value(), 20);
        assert_eq!(counter.get_factory(), Some(factory.address()));
        counter.double();
        assert_eq!(counter.value(), 40);
        // "b" was not upgraded.
        assert_eq!(ChildCounterHostRef::new(other, env.clone()).value(), 20);
        // The upgraded factory still has both.
        assert_eq!(env.child_address(&factory.address(), "a"), Some(address));
        assert_eq!(env.child_address(&factory.address(), "b"), Some(other));

        // A new counter is a V2 one.
        let new = factory.create_counter(String::from("c"), 1);
        ChildCounterV2HostRef::new(new, env.clone()).double();
        assert_eq!(ChildCounterV2HostRef::new(new, env.clone()).value(), 2);
        assert_eq!(factory.len(), 3);

        env.set_caller(env.get_account(3));
        assert_eq!(
            factory.try_upgrade_counters(vec![String::from("a")], 5),
            Err(AccessError::CallerNotTheOwner.into())
        );
    }

    #[test]
    fn arcade_creates_counters() {
        let env = odra_test::env();
        let factory =
            ChildCounterFactory::deploy(&env, ChildCounterFactoryInitArgs { max_start: 100 });
        let mut arcade = ChildCounterArcade::deploy(
            &env,
            ChildCounterArcadeInitArgs {
                factory: factory.address()
            }
        );
        let counter = arcade.open(String::from("arcade"));
        assert_eq!(factory.counter(String::from("arcade")), Some(counter));
        let counter = ChildCounterHostRef::new(counter, env.clone());
        assert_eq!(counter.value(), 1);
        assert_eq!(counter.get_factory(), Some(factory.address()));
    }

    #[test]
    fn child_deploys_standalone() {
        let env = odra_test::env();
        let owner = env.get_account(0);
        let mut counter = ChildCounter::deploy(&env, ChildCounterInitArgs { owner, start: 3 });
        // Without a factory, the deployer is the counter's "factory".
        assert_eq!(counter.get_factory(), Some(owner));
        counter.increment();
        assert_eq!(counter.value(), 4);
    }

    #[test]
    fn factory_without_init_and_upgrade() {
        let env = odra_test::env();
        let mut booth =
            TicketBooth::deploy_with_cfg(&env, NoArgs, InstallConfig::upgradable::<TicketBooth>());
        let alice = env.get_account(1);
        env.set_caller(alice);
        let address = booth.issue(String::from("front-row"));
        let ticket = TicketHostRef::new(address, env.clone());
        assert_eq!(ticket.holder(), Some(alice));
        assert_eq!(ticket.reissued(), 0);

        // The booth's own upgrade, by its deployer: it has no `upgrade`, so nothing runs.
        env.set_caller(env.get_account(0));
        let mut booth = TicketBooth::try_upgrade(&env, booth.address(), NoArgs).unwrap();
        // The ticket's upgrade runs through the booth's `upgrade` export.
        assert_eq!(booth.reissue(String::from("front-row")), address);
        assert_eq!(ticket.reissued(), 1);
        assert_eq!(ticket.holder(), Some(alice));
        assert_eq!(booth.len(), 1);
        assert_eq!(
            booth.try_reissue(String::from("back-row")),
            Err(ExecutionError::UnknownChild.into())
        );
    }
}
