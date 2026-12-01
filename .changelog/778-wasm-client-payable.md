### Fixed
- `odra-wasm-client-builder`: the client generated for a payable entry point no longer puts `attached_value`
  into the contract's own arguments. The amount goes only to the proxy caller, which passes it to the contract
  in `__cargo_purse`; the contract used to receive an extra `attached_value` argument it ignored. An entry
  point is payable when the schema says `is_payable` or lists a `__cargo_purse` argument; before, only the
  argument counted, so a schema with `is_payable` alone gave a plain call with no `attachedValue`. The
  generated JS API of payable entry points is unchanged (#778).
