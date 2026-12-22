### Added
- `odra::write_contract_schemas!()` for `bin/build_schema.rs`: in a split build (`ODRA_BUILD_PROTOCOL=3`, #953)
  it writes the schemas of all contracts of the build in one run, instead of one build and run per contract; the
  files are the same as before. `odra-build` writes the list of contracts for it (those the build enables that
  `Odra.toml` lists as contracts, not a factory's `child`), and `#[odra::module]` names each schema function
  `__odra_schema__<crate>::<module>` under the `odra_split_build` cfg. Without the cfg the macro does what the
  binary did before. The `build_schema` binaries of `examples`, `modules` and `benchmark` use it.
