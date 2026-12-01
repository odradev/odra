### Fixed
- **Can break a build**: a user error code is from 0 to 64534. 64535 is `ExecutionError::MaxUserError`, but
  `OdraError::user` accepted it as a user code, so a contract error 64535 and Odra's `MaxUserError` had one code
  and `ExecutionError::from_code` read it as `MaxUserError`. `OdraError::user` now gives `UserErrorTooHigh`
  (64536) for every code from 64535 up, and `#[odra::odra_error]` rejects a variant whose code, written or
  implied, is 64535 or more: such a variant always reverted with `UserErrorTooHigh` instead of its own code (#835).
