### Fixed
- **Can break a build** Macros: a payable entry point may not have an argument named `amount`; it is a compile
  error that points to `with_tokens` (CLI: `--attached_value`), since a caller could take the argument for the
  CSPR attached to the call. Entry points that are not payable keep `amount`. Before, such an entry point
  compiled and failed when called with attached CSPR: the generated `HostRef` and `ContractRef` put an extra
  `amount` argument holding the attached value in front of the entry point's own arguments, so a `u64` failed
  with `EarlyEndOfStream` and a `U512` silently got the attached value. The refs no longer send that argument
  either: no contract read it, the attached value travels in `CallDef::with_amount`, through the proxy caller's
  `attached_value` and the `cargo_purse` argument, as calls from `odra-cli` and `odra-wasm-client` already did
  (#936).
