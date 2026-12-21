### Added
- `odra-build`: `ODRA_BUILD_PROTOCOL=3`, the build of every contract of a crate in one wasm (#953). The per-crate
  variable lists the crate's contracts separated by commas (`ODRA_MODULE__odra_modules=Erc20,Cep18`); the crate
  gets one `odra_module` value per contract and the `odra_split_build` cfg, and embeds no schema file (cargo-odra
  writes each contract's schema into its split wasm). Protocols 1 and 2 are unchanged.
- `Odra.toml`: a factory's entry may name the contract it installs, `child = "<crate>::<Child>"`; a child from a
  dependency is linked into the build like a listed contract.
