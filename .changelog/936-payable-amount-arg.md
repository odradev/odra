### Fixed
- Macros: a payable entry point may have an argument named `amount`. The generated `HostRef` and `ContractRef`
  of a call with attached CSPR put an extra `amount` argument holding the attached value in front of the entry
  point's own arguments, and the entry point read its `amount` from that value: a `u64` failed with
  `EarlyEndOfStream`, a `U512` silently got the attached value instead of the caller's argument. No contract
  read that argument: the attached value travels in `CallDef::with_amount`, through the proxy caller's
  `attached_value` and the `cargo_purse` argument, as calls from `odra-cli` and `odra-wasm-client` already did.
  The refs no longer send it (#936).
