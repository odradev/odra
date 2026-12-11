### Fixed
- Livenet: `CSPR_CLOUD_AUTH_TOKEN` is sent. It was read and never used, so CSPR.cloud nodes
  (`https://node.cspr.cloud`, `https://node.testnet.cspr.cloud`) answered every request with
  `401 authorization is not provided`, token or not. When it is set, every JSON-RPC request and the
  event stream now carry the header `authorization: <token>`; without it, no such header (#903).
  On the wire the requests are otherwise the same: the client sends them through its own HTTP
  client instead of `casper-client`'s, which cannot carry a header, with the same JSON-RPC bodies
  and the same `casper_client::Error`s. A token that is not a valid header value is refused by
  `CasperClientConfiguration::from_env`; `CasperClient::new` and `TransactionWatcher::new` panic on one.
