//! Constants used in the system.

/// The key under which the events are stored.
pub const EVENTS: &str = casper_event_standard::EVENTS_DICT;

/// The key under which the events length is stored.
pub const EVENTS_LENGTH: &str = casper_event_standard::EVENTS_LENGTH;

/// The key under which the contract main purse URef is stored.
pub const CONTRACT_MAIN_PURSE: &str = "__contract_main_purse";

/// The key under which the contract cargo purse URef is stored.
pub const CONTRACT_CARGO_PURSE: &str = "__contract_cargo_purse";

/// The key under which the reentrancy guard status is stored.
pub const REENTRANCY_GUARD: [u8; 18] = *b"__reentrancy_guard";

/// The key under which the contract schema (Casper Contract Schema JSON) is stored.
pub const CONTRACT_SCHEMA_KEY: &str = "__contract_schema";

/// The key for account's cargo purse.
pub const CARGO_PURSE_KEY: &str = "__cargo_purse";

/// The key for the result bytes. It's used in test_env.
pub const RESULT_KEY: &str = "__result";

/// The arg name of a temporally purse that is used transfer tokens to a contract.
pub const CARGO_PURSE_ARG: &str = "cargo_purse";

/// The arg name of the contract package hash.
pub const PACKAGE_HASH_ARG: &str = "package_hash";

/// The arg name of the entry point.
pub const ENTRY_POINT_ARG: &str = "entry_point";

/// The arg name of the args.
pub const ARGS_ARG: &str = "args";

/// The arg name of the CSPR attached amount.
pub const ATTACHED_VALUE_ARG: &str = "attached_value";

/// The arg name for `amount` argument.
pub const AMOUNT_ARG: &str = "amount";

/// The arg name for the package hash key name.
pub const PACKAGE_HASH_KEY_NAME_ARG: &str = "odra_cfg_package_hash_key_name";

/// The arg name for the allow key override.
pub const ALLOW_KEY_OVERRIDE_ARG: &str = "odra_cfg_allow_key_override";

/// The arg name for the contract upgradeability setting.
pub const IS_UPGRADABLE_ARG: &str = "odra_cfg_is_upgradable";

/// Force upgrade group creation during upgrade.
pub const CREATE_UPGRADE_GROUP: &str = "odra_cfg_create_upgrade_group";

/// The arg name for telling the installer that the contract is being upgraded.
pub const IS_UPGRADE_ARG: &str = "odra_cfg_is_upgrade";

/// The arg name for telling the installer that the contract is performing a factory upgrade.
pub const IS_FACTORY_UPGRADE_ARG: &str = "odra_cfg_is_factory_upgrade";

/// The arg name for telling the installer the previous contract version.
pub const PACKAGE_HASH_TO_UPGRADE_ARG: &str = "odra_cfg_package_hash_to_upgrade";

/// Constructor name argument.
pub const CONSTRUCTOR_NAME_ARG: &str = "odra_cfg_constructor";

/// The state key name.
pub const STATE_KEY: &str = "state";

/// Constructor group name.
pub const CONSTRUCTOR_GROUP_NAME: &str = "constructor_group";

/// Constructor name
pub const CONSTRUCTOR_NAME: &str = "init";

/// Number of accounts created during spinning up the test environment.
pub const ACCOUNTS_NUMBER: u8 = 20;

pub const DEFAULT_BALANCE: u64 = 10_000_000_000_000_000_000;

pub const DEFAULT_MINIMUM_DELEGATION_AMOUNT: u64 = 500_000_000_000u64;

pub const DEFAULT_BID_AMOUNT: u64 = 5_000_000_000_000_000_000u64;

pub const DEFAULT_REWARD_AMOUNT: u64 = 2_500_000_000_000u64;

/// Amount of random bytes returned by pseudorandom_bytes
pub const RANDOM_BYTES_COUNT: usize = 32;

/// The arg a factory adds to the `init` and `upgrade` calls of its children: the kind of the
/// child, so the `init` and `upgrade` exports the factory and its children share can tell
/// them apart.
pub const CHILD_KIND_ARG: &str = "odra_cfg_child_kind";
