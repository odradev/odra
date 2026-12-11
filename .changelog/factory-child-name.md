### Fixed
- **Can break a build**: a factory no longer installs a child under a name that is taken. `new_contract`
  reverts with `ExecutionError::CannotOverrideKeys` when the name is already a named key of the factory
  (another child, the child's `<name>_access_token`, or the factory's own `state` and `__events*` keys),
  and when it is reserved: empty, starting with `__` or ending with `_access_token`. Before, anyone could
  call `new_contract` with the name of an existing child: the name and the access URef moved to the new
  child, `upgrade_child_contract` upgraded the new child instead, and the first child could no longer be
  upgraded through the factory; a child named `state` replaced the factory's own `state` key. The
  factory's wasm now ignores the `odra_cfg_*` arguments of a `new_contract` call (the key is the
  `contract_name`, the child is upgradable, no override), so a caller cannot ask for an override either;
  the generated ref and `odra-cli` send `odra_cfg_allow_key_override = false`, which a factory built with
  an earlier Odra still reads. A deployed factory gets the check when it is upgraded to a wasm built with
  this version. OdraVM refuses the same names.
