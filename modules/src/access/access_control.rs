//! Access Control module.
use super::events::*;
use crate::access::errors::Error;
use odra::prelude::*;

/// The role identifier.
pub type Role = [u8; 32];

/// The default admin role.
pub const DEFAULT_ADMIN_ROLE: Role = [0u8; 32];

/// This contract module enables the implementation of role-based access control mechanisms for children
/// modules.
///
/// Roles are identified by their 32-bytes identifier, which should be unique and exposed in the external API.
///
/// Roles can be used to represent a set of permissions, and the hasRole function is used to restrict
/// access to a function call.
///
/// Roles can be granted and revoked dynamically using the [`grant_role()`](AccessControl::grant_role) and
/// [`revoke_role()`](AccessControl::revoke_role) functions,
/// respectively. Each role has an associated admin role, and only accounts that have the role's admin role
/// can call grant_role and revoke_role.
///
/// By default, the admin role for all roles is [`DEFAULT_ADMIN_ROLE`], which means that only accounts with
/// this role can grant or revoke other roles.
///
/// More complex role relationships can be established using the [set_admin_role()](AccessControl::set_admin_role) function.
#[odra::module(events = [RoleAdminChanged, RoleGranted, RoleRevoked], errors = Error)]
pub struct AccessControl {
    roles: Mapping<(Role, Address), bool>,
    role_admin: Mapping<Role, Role>
}

#[odra::module]
impl AccessControl {
    /// Returns true if account has been granted `role`.
    pub fn has_role(&self, role: &Role, address: &Address) -> bool {
        self.roles.get_or_default(&(*role, *address))
    }

    /// Returns the admin role that controls `role`.
    ///
    /// The admin role may be changed using [set_admin_role()](AccessControl::set_admin_role).
    pub fn get_role_admin(&self, role: &Role) -> Role {
        let admin_role = self.role_admin.get(role);
        if let Some(admin) = admin_role {
            admin
        } else {
            DEFAULT_ADMIN_ROLE
        }
    }

    /// Grants `role` to `address`.
    ///
    /// If the role has been already granted - nothing happens,
    /// otherwise [`RoleGranted`] event is emitted.
    ///
    /// The caller must have `role`'s admin role.
    pub fn grant_role(&mut self, role: &Role, address: &Address) {
        self.check_role(&self.get_role_admin(role), &self.env().caller());
        self.unchecked_grant_role(role, address);
    }

    /// Grants `role` to `address`.
    ///
    /// If the role has been already revoked - nothing happens,
    /// otherwise [`RoleRevoked`] event is emitted.
    ///
    /// The caller must have `role`'s admin role.
    pub fn revoke_role(&mut self, role: &Role, address: &Address) {
        self.check_role(&self.get_role_admin(role), &self.env().caller());
        self.unchecked_revoke_role(role, address);
    }

    /// The function is used to remove a role from the account that initiated the call.
    ///
    /// One common way of managing roles is by using [`grant_role()`](Self::grant_role())
    /// and [`revoke_role()`](Self::revoke_role()).
    /// The purpose of revokeRole is to provide a mechanism for revoking privileges from an account
    /// in case it gets compromised.
    ///
    /// If the account had previously been granted the role, the function will trigger a `RoleRevoked` event.
    ///
    /// Note that only `address` is authorized to call this function.
    pub fn renounce_role(&mut self, role: &Role, address: &Address) {
        if address != &self.env().caller() {
            self.env().revert(Error::RoleRenounceForAnotherAddress);
        }
        self.unchecked_revoke_role(role, address);
    }
}

impl AccessControl {
    /// Ensures `address` has `role`. If not, reverts with [Error::MissingRole].
    pub fn check_role(&self, role: &Role, address: &Address) {
        if !self.has_role(role, address) {
            self.env().revert(Error::MissingRole);
        }
    }

    /// Sets `admin_role` as `role`'s admin role.
    ///
    /// Emits a `RoleAdminChanged` event.
    /// SECURITY: Do not expose this function publicly without proper access control.
    pub fn set_admin_role(&mut self, role: &Role, admin_role: &Role) {
        let previous_admin_role = self.get_role_admin(role);
        self.role_admin.set(role, *admin_role);
        self.env().emit_event(RoleAdminChanged {
            role: *role,
            previous_admin_role,
            new_admin_role: *admin_role
        });
    }

    /// Grants `role` to `address`.
    ///
    /// Internal function without access restriction.
    /// This function should be used to setup the initial access control.
    ///
    /// May emit a `RoleGranted` event.
    /// SECURITY: Do not expose this function publicly without proper access control.
    pub fn unchecked_grant_role(&mut self, role: &Role, address: &Address) {
        if !self.has_role(role, address) {
            self.roles.set(&(*role, *address), true);
            self.env().emit_event(RoleGranted {
                role: *role,
                address: *address,
                sender: self.env().caller()
            });
        }
    }

    /// Revokes `role` from `address`.
    ///
    /// Internal function without access restriction.
    /// This function should be used to setup the initial access control.
    ///
    /// May emit a `RoleRevoked` event.
    /// SECURITY: Do not expose this function publicly without proper access control.
    pub fn unchecked_revoke_role(&mut self, role: &Role, address: &Address) {
        if self.has_role(role, address) {
            self.roles.set(&(*role, *address), false);
            self.env().emit_event(RoleRevoked {
                role: *role,
                address: *address,
                sender: self.env().caller()
            });
        }
    }
}

/// Contracts the tests deploy. They are outside `cfg(test)` and listed in `Odra.toml`, so
/// `cargo odra test -b casper` builds them to wasm and the tests run on both backends.
mod utils {
    #![allow(missing_docs)]
    #![allow(dead_code)]
    use super::*;

    #[odra::module]
    pub struct AccessControlled {
        access_control: SubModule<AccessControl>
    }

    #[odra::module]
    impl AccessControlled {
        pub fn init(&mut self) {
            let caller = self.env().caller();
            self.access_control
                .unchecked_grant_role(&DEFAULT_ADMIN_ROLE, &caller);
        }

        delegate! {
            to self.access_control {
                fn has_role(&self, role: &Role, address: &Address) -> bool;
                fn get_role_admin(&self, role: &Role) -> Role;
                fn grant_role(&mut self, role: &Role, address: &Address);
                fn revoke_role(&mut self, role: &Role, address: &Address);
                fn renounce_role(&mut self, role: &Role, address: &Address);
                fn set_admin_role(&mut self, role: &Role, admin_role: &Role);
                fn unchecked_grant_role(&mut self, role: &Role, address: &Address);
                fn unchecked_revoke_role(&mut self, role: &Role, address: &Address);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::utils::*;
    use super::*;
    use crate::test_utils::last_event_is;
    use odra::host::{Deployer, HostEnv, NoArgs};

    const ROLE: Role = [1u8; 32];
    const OTHER_ADMIN_ROLE: Role = [2u8; 32];

    fn setup() -> (HostEnv, AccessControlledHostRef, Address, Address, Address) {
        let env = odra_test::env();
        let contract = AccessControlled::deploy(&env, NoArgs);
        let (admin, user1, user2) = (env.get_account(0), env.get_account(1), env.get_account(2));
        (env, contract, admin, user1, user2)
    }

    #[test]
    fn init_grants_the_default_admin_role() {
        let (env, contract, admin, user1, _) = setup();

        assert!(contract.has_role(&DEFAULT_ADMIN_ROLE, &admin));
        assert!(!contract.has_role(&DEFAULT_ADMIN_ROLE, &user1));
        assert!(env.emitted_event(
            &contract,
            RoleGranted {
                role: DEFAULT_ADMIN_ROLE,
                address: admin,
                sender: admin
            }
        ));
    }

    #[test]
    fn role_admin_defaults_to_the_default_admin_role() {
        let (_, contract, ..) = setup();

        assert_eq!(contract.get_role_admin(&ROLE), DEFAULT_ADMIN_ROLE);
        assert_eq!(
            contract.get_role_admin(&DEFAULT_ADMIN_ROLE),
            DEFAULT_ADMIN_ROLE
        );
    }

    #[test]
    fn admin_grants_and_revokes_a_role() {
        let (env, mut contract, admin, user1, _) = setup();

        contract.grant_role(&ROLE, &user1);
        assert!(contract.has_role(&ROLE, &user1));
        assert!(last_event_is(
            &env,
            &contract,
            RoleGranted {
                role: ROLE,
                address: user1,
                sender: admin
            }
        ));

        contract.revoke_role(&ROLE, &user1);
        assert!(!contract.has_role(&ROLE, &user1));
        assert!(last_event_is(
            &env,
            &contract,
            RoleRevoked {
                role: ROLE,
                address: user1,
                sender: admin
            }
        ));
    }

    #[test]
    fn caller_without_the_admin_role_cannot_grant_or_revoke() {
        let (env, mut contract, admin, user1, user2) = setup();
        contract.grant_role(&ROLE, &user2);

        env.set_caller(user1);
        assert_eq!(
            contract.try_grant_role(&ROLE, &user1),
            Err(Error::MissingRole.into())
        );
        assert_eq!(
            contract.try_revoke_role(&ROLE, &user2),
            Err(Error::MissingRole.into())
        );
        assert!(!contract.has_role(&ROLE, &user1));
        assert!(contract.has_role(&ROLE, &user2));

        // Holding the role itself does not allow granting or revoking it.
        env.set_caller(user2);
        assert_eq!(
            contract.try_grant_role(&ROLE, &user1),
            Err(Error::MissingRole.into())
        );
        assert_eq!(
            contract.try_revoke_role(&ROLE, &user2),
            Err(Error::MissingRole.into())
        );
        assert!(contract.has_role(&ROLE, &user2));
        assert!(contract.has_role(&DEFAULT_ADMIN_ROLE, &admin));
    }

    #[test]
    fn granting_twice_or_revoking_a_missing_role_emits_nothing() {
        let (env, mut contract, _, user1, user2) = setup();

        contract.grant_role(&ROLE, &user1);
        let events = env.events_count(&contract);
        contract.grant_role(&ROLE, &user1);
        contract.unchecked_grant_role(&ROLE, &user1);
        assert_eq!(env.events_count(&contract), events);
        assert!(contract.has_role(&ROLE, &user1));

        contract.revoke_role(&ROLE, &user2);
        contract.unchecked_revoke_role(&ROLE, &user2);
        assert_eq!(env.events_count(&contract), events);

        contract.revoke_role(&ROLE, &user1);
        let events = env.events_count(&contract);
        contract.revoke_role(&ROLE, &user1);
        assert_eq!(env.events_count(&contract), events);
        assert!(!contract.has_role(&ROLE, &user1));
    }

    #[test]
    fn an_account_renounces_only_its_own_role() {
        let (env, mut contract, _, user1, user2) = setup();
        contract.grant_role(&ROLE, &user1);
        contract.grant_role(&ROLE, &user2);

        env.set_caller(user1);
        assert_eq!(
            contract.try_renounce_role(&ROLE, &user2),
            Err(Error::RoleRenounceForAnotherAddress.into())
        );
        assert!(contract.has_role(&ROLE, &user2));

        contract.renounce_role(&ROLE, &user1);
        assert!(!contract.has_role(&ROLE, &user1));
        assert!(last_event_is(
            &env,
            &contract,
            RoleRevoked {
                role: ROLE,
                address: user1,
                sender: user1
            }
        ));
    }

    #[test]
    fn set_admin_role_moves_the_control_of_a_role() {
        let (env, mut contract, admin, user1, user2) = setup();

        contract.set_admin_role(&ROLE, &OTHER_ADMIN_ROLE);
        assert_eq!(contract.get_role_admin(&ROLE), OTHER_ADMIN_ROLE);
        assert!(last_event_is(
            &env,
            &contract,
            RoleAdminChanged {
                role: ROLE,
                previous_admin_role: DEFAULT_ADMIN_ROLE,
                new_admin_role: OTHER_ADMIN_ROLE
            }
        ));

        // The default admin no longer controls the role, a holder of the new admin role does.
        assert_eq!(
            contract.try_grant_role(&ROLE, &user2),
            Err(Error::MissingRole.into())
        );
        contract.grant_role(&OTHER_ADMIN_ROLE, &user1);
        env.set_caller(user1);
        contract.grant_role(&ROLE, &user2);
        assert!(contract.has_role(&ROLE, &user2));

        // The previous admin role is reported on the next change.
        env.set_caller(admin);
        contract.set_admin_role(&ROLE, &DEFAULT_ADMIN_ROLE);
        assert!(last_event_is(
            &env,
            &contract,
            RoleAdminChanged {
                role: ROLE,
                previous_admin_role: OTHER_ADMIN_ROLE,
                new_admin_role: DEFAULT_ADMIN_ROLE
            }
        ));
    }
}
