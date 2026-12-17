### Added
- Templates `cep18`, `cep95`, `full` and `workspace`: a `gas_costs` test that prints what the install and the
  calls cost on the Casper VM (`cargo odra test -b casper gas_costs -- --nocapture`), to set the gas limits of
  the generated CLI (#948).

### Fixed
- Templates: the scenarios of the `cep18` (`transfer`) and `workspace` (`flip`, `flap`) CLIs set a gas limit of
  0.05 CSPR, below the 2.5 CSPR minimum payment of mainnet, testnet and NCTL, so a node rejected the transaction
  (`Invalid payment amount`). Every CLI call now sets 2.5 CSPR, and the install limits come from the `gas_costs`
  measurements with a margin, with a comment saying so (#948).
