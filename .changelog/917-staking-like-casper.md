### Fixed
- OdraVM: `get_validator_info(..).staked_amount` is the validator's own stake, without the delegations to it, as on
  Casper. Delegating and undelegating no longer change it; the auction rewards are still split by the validator's own
  stake plus its delegations (#917).
- OdraVM: undelegating more than the delegation unbonds the whole delegation, as the Casper auction caps the amount. It
  panicked. Undelegating without a delegation reverts with the error CasperVM reports for the auction's
  `DelegatorNotFound` instead of panicking (#917).
- CasperVM: `HostEnv::delegated_amount(delegator, validator)` returns the delegation of `delegator`. It returned the
  first delegation to `validator`, whoever made it (#917).
