### Added
- `odra::factory`: the core of factories with their own logic. `Children<T>` is a submodule that deploys
  contracts of one type `T: FactoryChild` from any entry point of the factory (`deploy(name, init_args)`),
  upgrades them to the code in the factory's current wasm (`upgrade(name, upgrade_args)`), finds them
  (`get`, `get_or_revert`, `name_of`) and lists them in batches (`len`, `names(offset, limit)`). It checks
  no access: the factory's own entry points do (e.g. with `Ownable`). The child's `init` and `upgrade` see
  the factory as their caller. `Children::upgrade` also takes over the children of a factory generated
  with `factory = on`, found under the same names. Emits `ChildDeployed` / `ChildUpgraded { kind, name,
  address }`. New errors `ChildNameTaken`, `InvalidChildName`, `UnknownChild` and `ChildCodeMissing`.
  The backends implement `ContractContext::install_child`, `upgrade_child` and `child_address` (wasm-env:
  `install_factory_child`, `upgrade_factory_child`, `factory_child`, `child_kind_arg`, and
  `with_child_templates` for the entry points of such a factory; OdraVM). The macros
  that generate `FactoryChild` (`factory = Factory` on the child, `factory_of = Child` on the factory) come
  in a follow-up PR.

### Changed
- wasm-env: a contract is installed as a generated factory (with `migrate_events` and the factory group)
  only when it has both `new_contract` and `upgrade_child_contract`, so a module with an entry point of its
  own named `new_contract` is installed as a plain contract.

### Fixed
- CasperVM (`cargo odra test -b casper`): a revert with an Odra error the test backend did not list by
  name (the new `Children` errors, `InvalidArg`, `PathIndexOutOfBounds` and others) comes back as that
  `ExecutionError`, as on OdraVM, instead of a user error with a generic name.
