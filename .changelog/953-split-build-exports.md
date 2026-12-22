### Added
- Macros and `odra-casper-wasm-env`: groundwork for building every contract of a crate in one build (#953).
  With the new `odra_split_build` cfg, the wasm parts export each function as
  `__odra__<crate>::<module>__<fn>` instead of its plain name, and `call()` takes the contract schema from a
  buffer reserved in the wasm (`odra_casper_wasm_env::injected_schema`, capacity `ODRA_SCHEMA_CAPACITY`,
  64 KiB by default), which cargo-odra fills after cutting one wasm per contract out of the build. Nothing
  sets the cfg yet (odra-build and cargo-odra follow), so today's builds and their wasm are unchanged.
