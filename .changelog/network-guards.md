### Changed
- `odra-cli`: the default signing transport depends on the chain. It is `cspr-cloud` only on `casper-test` and
  `casper`, the chains CSPR.cloud serves, and `none` on any other chain, e.g. NCTL. There, a transaction that
  needs other signatures is refused with a hint to `--offline <dir>`, where before it failed with a CSPR.cloud
  error. A transport set in `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT` is kept, and `config` warns when it is
  `cspr-cloud` on another chain. `SigningTransportConfig::default_for_chain` and `cspr_cloud_serves` are new in
  `odra-casper-livenet-env`.

### Fixed
- `odra-casper-rpc-client`: an events stream from another network than the node (e.g. a mainnet
  `ODRA_CASPER_LIVENET_EVENTS_URL` next to a testnet node) used to keep a transaction waiting until its timeout,
  and with a signing transport that is the TTL, up to 2 hours. Now it fails at the first block of the stream:
  the watcher asks the node for the block at that height (`chain_get_block`). If the node's block there has
  another hash, the error names both URLs. If the node still has no block there after 2 minutes, it fails too.
