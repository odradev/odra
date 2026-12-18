### Fixed
- Livenet: `balance_of` of an account that is not on chain yet (a new key, before the first transfer to it)
  is 0, as on OdraVM and the Casper VM, instead of a panic with "Account ... does not exist". So `whoami`
  of an unfunded key prints its address, public key and a balance of 0 CSPR. What needs the account's
  purse still fails with that message, and a contract address that is not on chain is still an error.
