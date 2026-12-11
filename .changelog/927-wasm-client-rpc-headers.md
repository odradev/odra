### Added
- `odra-wasm-client`: `OdraWasmClient.setNodeHeaders(headers)` and `setSpeculativeNodeHeaders(headers)` set the HTTP
  headers of every request to the node and to the speculative execution node, e.g.
  `{ Authorization: "<CSPR.cloud token>" }` or `{ Authorization: proxy.RpcDigestToken }` from CSPR.click's
  `getCsprCloudProxy()` (#927). So a page can read through CSPR.cloud (`https://node.testnet.cspr.cloud`,
  `https://node-specexec.testnet.cspr.cloud/rpc`) instead of the public odra.dev proxies. Each endpoint has its own
  headers, so a token is not sent to the other one; contract clients made earlier from the same client send them too.
  The requests go through the client's own HTTP client instead of `casper-client`'s, which cannot carry a header,
  with the same JSON-RPC bodies and the same `casper_client::Error`s.
