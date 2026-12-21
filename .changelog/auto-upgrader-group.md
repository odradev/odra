### Changed
- Casper: an upgrade creates the contract's `upgrader_group` when the package has none (a contract installed with
  Odra 2.2 or earlier, or without Odra), so `UpgradeConfig::force_create_upgrade_group` and the CLI's
  `--force-create-upgrade-group` are no longer needed. The upgrade wasm stops reading `odra_cfg_create_upgrade_group`;
  the flag is still sent for wasm built with Odra 2.12 or earlier.

### Added
- `CasperVm::remove_contract_user_group`: removes a user group from a contract's package, to test upgrades of
  contracts installed without Odra's groups.
