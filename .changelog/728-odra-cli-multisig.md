### Added
- odra-cli: calls from a multisig account (#728). When the loaded keys do not reach the `deployment` threshold of
  the account set by `ODRA_CASPER_LIVENET_ACCOUNT`, `contract`, `transfer`, `deploy`, `upgrade` and `scenario` hand
  the transaction to a signing transport instead of refusing it: by default an awaiting transaction on CSPR.cloud
  (needs `CSPR_CLOUD_AUTH_TOKEN`, on `casper-test` and `casper`), or with the global `--offline <DIR>` a transaction
  file `DIR/<hash>.json`. The CLI prints the hash, the missing weight, the expiry and what the other signers run
  (`cargo odra tx sign`), waits until the node executes it and returns the result as before. A command hands at most
  one transaction to the transport: a second one stops it before it is sent.
- odra-cli: `ScenarioMetadata::SINGLE_TX` (default `false`). On a multisig account whose loaded keys do not reach
  `deployment`, only a scenario declaring it runs, with one transaction; any other is refused before it starts. The
  examples' `erc20-transfer` declares it.
- Livenet: `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT=none|cspr-cloud|offline:<dir>` chooses the signing transport of a
  multisig account without code (`none`, the library's default, refuses such a transaction as before);
  `limit_signing_rounds` limits the transactions a process hands to it. CSPR.cloud needs the new `cspr-cloud` feature
  of `odra-casper-rpc-client` and `odra-casper-livenet-env` (odra-cli enables it).
- odra-cli: `config` shows the account and the signing transport.

### Fixed
- `odra-casper-signing`: a transaction file is written without the `parsed` field of its `CLValue`s and read with or
  without it, and so is a transaction fetched from CSPR.cloud. casper-types writes `parsed` only with its
  `json-schema` feature (on in odra-cli through casper-client) and refuses it without that feature (cargo-odra), so a
  file written by odra-cli could not be signed with `cargo odra tx sign`. The field is not part of the hash.

### Changed
- **Can break a build**: `CasperClientConfiguration` has a new field `signing_transport: SigningTransportConfig`; a
  configuration written out field by field needs `signing_transport: Default::default()`.
