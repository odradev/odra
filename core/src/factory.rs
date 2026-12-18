//! Factory contracts with their own logic: a module that deploys and upgrades contracts of one
//! type, its children, from its own entry points.
//!
//! A factory is an ordinary module with a [Children] submodule. The code of the children is
//! built into the factory's wasm, and [FactoryChild] tells the backend where to find it. The
//! factory decides who may deploy or upgrade a child: [Children] checks no access itself.
//!
//! A child installed by [Children::deploy] runs its `init` with the factory as the caller, and
//! [Children::upgrade] runs the child's `upgrade` the same way, so a child may trust its
//! factory. The children of a factory generated with `factory = on` can be upgraded by
//! [Children::upgrade] too: they are found under the same names.

use crate::casper_types::{
    bytesrepr::{self, FromBytes, ToBytes},
    CLType, CLTyped, EntryPoints, RuntimeArgs
};
use crate::contract_def::{Event, HasEvents, IntoEvent};
use crate::entry_point_callback::EntryPointsCallerFn;
use crate::module::{Module, ModuleComponent};
use crate::prelude::*;
use crate::ContractEnv;
use casper_event_standard::{EventInstance, Schema};

/// The longest child name, in bytes, [Children::deploy] accepts.
pub const MAX_CHILD_NAME_LENGTH: usize = 64;

/// A contract a factory deploys with [Children].
///
/// Implemented by `#[odra::module(factory = Factory)]` on the child.
pub trait FactoryChild {
    /// The name of the child type, as [ChildDeployed] and [ChildUpgraded] report it: the
    /// struct's ident, so it names the version of the child's code (`Counter`, after an upgrade
    /// `CounterV2`). The child's `name` in the factory identifies it across versions.
    const KIND: &'static str;
    /// The arguments of the child's `init`.
    type InitArgs: Into<RuntimeArgs>;
    /// The arguments of the child's `upgrade`.
    type UpgradeArgs: Into<RuntimeArgs>;

    /// Where the backend finds the code of the child.
    fn child_code() -> ChildCode;
}

/// Installs (or upgrades) the child under a name with the given `init` (or `upgrade`)
/// arguments, from a factory compiled to wasm; see [WasmChildInstaller].
pub type WasmChildInstallFn = fn(&str, &ChildCode, RuntimeArgs) -> OdraResult<Address>;

/// The wasm backend's code that installs and upgrades children, carried by [ChildCode::wasm].
///
/// It travels with the child's code rather than sitting behind a method of the contract
/// environment: the environment is a trait object every contract holds, so whatever its
/// methods call stays in every contract's wasm. Through [ChildCode] the install code is
/// reachable only from a factory, and a contract that deploys no children does not store it.
#[derive(Clone, Copy)]
pub struct WasmChildInstaller {
    /// Installs a child, for [Children::deploy].
    pub install: WasmChildInstallFn,
    /// Upgrades a child, for [Children::upgrade].
    pub upgrade: WasmChildInstallFn
}

/// A factory with its own logic: `#[odra::module(factory_of = Child)]` implements it.
///
/// The bound on [FactoryOf::Child] checks at compile time that the child names this factory
/// in its own `#[odra::module(factory = ..)]`, so the child's code is in the factory's wasm.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a factory with its own logic",
    label = "named as a factory here",
    note = "add `factory_of = <child>` to the `#[odra::module]` of the factory's impl block"
)]
pub trait FactoryOf {
    /// The type of the children the factory deploys.
    type Child: FactoryChild + ChildOf<Self>;
}

/// A child whose code is in the wasm of the factory `F`: `#[odra::module(factory = F)]` on the
/// child's impl block implements it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not name `{F}` as its factory",
    label = "the child of `{F}`",
    note = "add `factory = {F}` to the `#[odra::module]` of the child's impl block"
)]
pub trait ChildOf<F: ?Sized> {
    /// The entry points the child adds to the factory's wasm: all of the child's but `init` and
    /// `upgrade`, which the factory runs for it.
    const ENTRY_POINT_NAMES: &'static [&'static str];
}

/// Whether `name` is one of `names`; for the compile-time check that a factory and its child
/// share no entry point name.
#[doc(hidden)]
pub const fn contains_name(names: &[&str], name: &str) -> bool {
    let mut i = 0;
    while i < names.len() {
        if str_eq(names[i], name) {
            return true;
        }
        i += 1;
    }
    false
}

const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The code of a [FactoryChild], as a backend needs it to install or upgrade the child.
///
/// A backend that runs contracts natively (OdraVM) uses the entry points caller; a factory
/// compiled to wasm hands the host the child's entry points, which the host cuts out of the
/// factory's wasm, and the child's event schemas, with the wasm backend's [WasmChildInstaller].
#[derive(Clone, Copy)]
pub struct ChildCode {
    kind: &'static str,
    entry_points_caller: Option<EntryPointsCallerFn>,
    entry_points: Option<fn() -> EntryPoints>,
    event_schemas: fn() -> BTreeMap<String, Schema>,
    installer: Option<WasmChildInstaller>
}

impl ChildCode {
    /// The code of a child run natively, by its entry points caller.
    pub fn native(
        kind: &'static str,
        entry_points_caller: EntryPointsCallerFn,
        event_schemas: fn() -> BTreeMap<String, Schema>
    ) -> Self {
        Self {
            kind,
            entry_points_caller: Some(entry_points_caller),
            entry_points: None,
            event_schemas,
            installer: None
        }
    }

    /// The code of a child built into the factory's wasm: its entry points, as installed, and
    /// the wasm backend's `installer`.
    pub fn wasm(
        kind: &'static str,
        entry_points: fn() -> EntryPoints,
        event_schemas: fn() -> BTreeMap<String, Schema>,
        installer: WasmChildInstaller
    ) -> Self {
        Self {
            kind,
            entry_points_caller: None,
            entry_points: Some(entry_points),
            event_schemas,
            installer: Some(installer)
        }
    }

    /// The name of the child type.
    pub fn kind(&self) -> &'static str {
        self.kind
    }

    /// The entry points caller of a child run natively.
    pub fn entry_points_caller(&self) -> Option<EntryPointsCallerFn> {
        self.entry_points_caller
    }

    /// The entry points of a child built into the factory's wasm.
    pub fn entry_points(&self) -> Option<EntryPoints> {
        self.entry_points.map(|f| f())
    }

    /// The event schemas of the child.
    pub fn event_schemas(&self) -> BTreeMap<String, Schema> {
        (self.event_schemas)()
    }

    /// The wasm backend's install code of a child built into the factory's wasm.
    pub fn installer(&self) -> Option<WasmChildInstaller> {
        self.installer
    }
}

/// The children of a factory: deploys and upgrades contracts of type `T` and remembers them by
/// name.
///
/// A submodule of the factory: `counters: SubModule<Children<Counter>>`. It checks no access,
/// the factory's entry points do. Its state changing functions are not entry points; expose the
/// reads with `delegate!`.
pub struct Children<T> {
    env: Rc<ContractEnv>,
    names: List<String>,
    names_by_address: Mapping<Address, String>,
    phantom: core::marker::PhantomData<T>
}

impl<T> Module for Children<T> {
    fn new(env: Rc<ContractEnv>) -> Self {
        Self {
            names: ModuleComponent::instance(env.clone(), 1),
            names_by_address: ModuleComponent::instance(env.clone(), 2),
            env,
            phantom: core::marker::PhantomData
        }
    }

    fn env(&self) -> Rc<ContractEnv> {
        self.env.clone()
    }
}

impl<T> HasEvents for Children<T> {
    fn events() -> Vec<Event> {
        vec![ChildDeployed::into_event(), ChildUpgraded::into_event()]
    }

    fn event_schemas() -> BTreeMap<String, Schema> {
        BTreeMap::from([
            (ChildDeployed::name(), ChildDeployed::schema()),
            (ChildUpgraded::name(), ChildUpgraded::schema())
        ])
    }
}

impl<T: FactoryChild> Children<T> {
    /// Installs a child under `name` and runs its `init` with `args`, the factory being the
    /// caller. Emits [ChildDeployed] and returns the address of the child.
    ///
    /// Reverts with [ExecutionError::InvalidChildName] for an empty name or one longer than
    /// [MAX_CHILD_NAME_LENGTH] bytes, with [ExecutionError::ChildNameTaken] when the factory
    /// already has a child under `name`, with [ExecutionError::CannotOverrideKeys] when the
    /// name is reserved (it starts with `__` or ends with `_access_token`) or taken by the
    /// factory's own keys, and with whatever the child's `init` reverts with. Nothing is
    /// installed then.
    pub fn deploy(&mut self, name: &str, args: T::InitArgs) -> Address {
        if name.is_empty() || name.len() > MAX_CHILD_NAME_LENGTH {
            self.env.revert(ExecutionError::InvalidChildName);
        }
        if self.env.child_address(name).is_some() {
            self.env.revert(ExecutionError::ChildNameTaken);
        }
        let address = self
            .env
            .install_child(name, &T::child_code(), args.into())
            .unwrap_or_revert(&self.env);
        self.names.push(String::from(name));
        self.names_by_address.set(&address, String::from(name));
        self.env.emit_event(ChildDeployed {
            kind: String::from(T::KIND),
            name: String::from(name),
            address
        });
        address
    }

    /// Upgrades the child under `name` to the code of `T` in the factory's current wasm and
    /// runs its `upgrade` with `args`, the factory being the caller. Emits [ChildUpgraded] and
    /// returns the address of the child, which does not change.
    ///
    /// The child may have been deployed by an earlier version of the factory, also by a factory
    /// generated with `factory = on`; such a child is remembered from now on.
    ///
    /// Reverts with [ExecutionError::UnknownChild] when the factory has no child under `name`.
    pub fn upgrade(&mut self, name: &str, args: T::UpgradeArgs) -> Address {
        if self.env.child_address(name).is_none() {
            self.env.revert(ExecutionError::UnknownChild);
        }
        let address = self
            .env
            .upgrade_child(name, &T::child_code(), args.into())
            .unwrap_or_revert(&self.env);
        if self.names_by_address.get(&address).is_none() {
            self.names.push(String::from(name));
            self.names_by_address.set(&address, String::from(name));
        }
        self.env.emit_event(ChildUpgraded {
            kind: String::from(T::KIND),
            name: String::from(name),
            address
        });
        address
    }

    /// The address of the child under `name`, if there is one.
    pub fn get(&self, name: &str) -> Option<Address> {
        self.env.child_address(name)
    }

    /// The address of the child under `name`; reverts with [ExecutionError::UnknownChild] if
    /// there is none.
    pub fn get_or_revert(&self, name: &str) -> Address {
        self.get(name)
            .unwrap_or_revert_with(&self.env, ExecutionError::UnknownChild)
    }

    /// The name of the child at `address`, if this factory deployed it or has upgraded it.
    pub fn name_of(&self, address: &Address) -> Option<String> {
        self.names_by_address.get(address)
    }

    /// The number of children deployed, or adopted by an upgrade.
    pub fn len(&self) -> u32 {
        self.names.len()
    }

    /// Whether there are no children.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// At most `limit` child names, from the `offset`-th in deployment order; for migrations
    /// split into batches.
    pub fn names(&self, offset: u32, limit: u32) -> Vec<String> {
        let end = offset.saturating_add(limit).min(self.names.len());
        (offset..end).filter_map(|i| self.names.get(i)).collect()
    }
}

/// Emitted by [Children::deploy].
#[derive(PartialEq, Eq, Debug, Clone)]
pub struct ChildDeployed {
    /// The child type, [FactoryChild::KIND].
    pub kind: String,
    /// The name of the child in the factory.
    pub name: String,
    /// The address of the child.
    pub address: Address
}

/// Emitted by [Children::upgrade].
#[derive(PartialEq, Eq, Debug, Clone)]
pub struct ChildUpgraded {
    /// The child type after the upgrade, [FactoryChild::KIND].
    pub kind: String,
    /// The name of the child in the factory.
    pub name: String,
    /// The address of the child.
    pub address: Address
}

macro_rules! child_event {
    ($event:ident, $name:literal) => {
        impl CLTyped for $event {
            fn cl_type() -> CLType {
                CLType::Any
            }
        }

        impl ToBytes for $event {
            fn to_bytes(&self) -> Result<Vec<u8>, bytesrepr::Error> {
                let mut bytes = Vec::with_capacity(self.serialized_length());
                bytes.append(&mut concat!("event_", $name).to_bytes()?);
                bytes.append(&mut self.kind.to_bytes()?);
                bytes.append(&mut self.name.to_bytes()?);
                bytes.append(&mut self.address.to_bytes()?);
                Ok(bytes)
            }

            fn serialized_length(&self) -> usize {
                concat!("event_", $name).serialized_length()
                    + self.kind.serialized_length()
                    + self.name.serialized_length()
                    + self.address.serialized_length()
            }
        }

        impl FromBytes for $event {
            fn from_bytes(bytes: &[u8]) -> Result<(Self, &[u8]), bytesrepr::Error> {
                let (_, bytes) = String::from_bytes(bytes)?;
                let (kind, bytes) = String::from_bytes(bytes)?;
                let (name, bytes) = String::from_bytes(bytes)?;
                let (address, bytes) = Address::from_bytes(bytes)?;
                Ok((
                    Self {
                        kind,
                        name,
                        address
                    },
                    bytes
                ))
            }
        }

        impl EventInstance for $event {
            fn name() -> String {
                String::from($name)
            }

            fn schema() -> Schema {
                let mut schema = Schema::new();
                schema.with_elem("kind", String::cl_type());
                schema.with_elem("name", String::cl_type());
                schema.with_elem("address", Address::cl_type());
                schema
            }
        }
    };
}

child_event!(ChildDeployed, "ChildDeployed");
child_event!(ChildUpgraded, "ChildUpgraded");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_round_trip() {
        let event = ChildDeployed {
            kind: String::from("Counter"),
            name: String::from("alice"),
            address: Address::Contract(crate::casper_types::contracts::ContractPackageHash::new(
                [7; 32]
            ))
        };
        let bytes = event.to_bytes().unwrap();
        assert_eq!(bytes.len(), event.serialized_length());
        assert_eq!(ChildDeployed::from_bytes(&bytes).unwrap(), (event, &[][..]));
        assert_eq!(
            String::from_bytes(&bytes).unwrap().0,
            String::from("event_ChildDeployed")
        );
    }

    #[test]
    fn contains_name_compares_whole_names() {
        const NAMES: &[&str] = &["value", "increment"];
        const _: () = assert!(contains_name(NAMES, "value"));
        assert!(contains_name(NAMES, "increment"));
        assert!(!contains_name(NAMES, "val"));
        assert!(!contains_name(NAMES, "values"));
        assert!(!contains_name(&[], "value"));
    }
}
