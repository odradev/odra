### Added
- odra-cli: `child <Factory> <name> <entry point>` calls an entry point of the child a factory keeps under
  `name`, with the entry point's arguments as with `contract` (`--gas`, `--attached_value`, `--print-events`;
  the child's events are printed under `<Factory>/<name>`). Registered with
  `OdraCli::factory_children::<Factory, Child>()`, or `named_factory_children::<Child>(name)` for a factory
  stored under another name in the contracts file. The child's address is read from the factory, so children
  need no entries in the contracts file. Works for a factory with its own logic (`factory_of`, `Children`) and
  for one generated with `factory = on`. A child named like one of its entry points can't be called this way.
- `HostEnv::child_address(factory, name)`: the child a factory keeps under `name`, read from the state without
  calling the factory (`HostContext::child_address`, implemented by OdraVM, CasperVM and livenet; the default
  finds none). `CasperClient::get_named_key` reads the key under a named key of a contract.

### Fixed
- Livenet: a read call of a factory with its own logic (e.g. `Children::get` behind `counter(name)`), which runs
  on the host, found no child: the livenet contract environment did not implement
  `ContractContext::child_address`. It reads the factory's named keys now. The same for an `#[odra(offchain)]`
  function on the Casper test VM.
