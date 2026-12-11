### Fixed
- Payable calls: a balance found in the cargo purse before a payable call (an account's
  `__cargo_purse`, a contract's `__contract_cargo_purse`) is moved back to the main purse. Before,
  the proxy caller refused the call (`ApiError::Unhandled`), and from a contract the balance reached
  the callee on top of the attached amount. The callee now gets exactly the attached amount.
