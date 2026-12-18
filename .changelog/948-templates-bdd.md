### Added
- Templates `cep18`, `cep95` and `full`: scenario tests with `odra-bdd`. `tests/features/` describes the sample
  contract in Gherkin (transfers and allowances of the token, minting and burning of the NFT, the flipper),
  `tests/steps/` holds the steps, and the `bdd` test target (`harness = false`) runs them, so `cargo odra test`
  runs them on OdraVM and `cargo odra test -b casper` on the Casper VM; `cargo test --test bdd` runs only them.
  A project starts with them instead of adding them by hand. Needs cargo-odra 0.2.3 or newer, which turns the
  `#odra_bdd_dependency` placeholder into the `odra-bdd` dependency; an older one leaves it as a comment and
  the scenarios do not compile (#948).

### Changed
- CI installs cargo-odra from `release/0.2.3` (was `release/0.2.1`) to generate the templates (#948).
