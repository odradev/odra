### Fixed
- Livenet, `odra-casper-rpc-client` and `odra-wasm-client`: the balance of a contract that has not moved CSPR yet is
  zero instead of an error (#925). Odra creates a contract's `__contract_main_purse` the first time it needs one,
  and until then `ContractEnv::self_balance` in a livenet getter and `HostEnv::balance_of` of the contract panicked
  with `Contract missing __contract_main_purse named key`, and the wasm client's `getBalance` rejected; on chain
  `self_balance` answers 0. An address that does not exist on chain is still an error, and `get_main_purse` still
  reports the missing purse.
