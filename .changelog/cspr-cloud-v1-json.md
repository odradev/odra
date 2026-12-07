### Fixed
- `odra-casper-signing`, feature `cspr-cloud`: `CsprCloudTransport` sends a `TransactionV1` to
  `/awaiting-transactions` in the node's JSON (`args`, `entry_point`, `scheduling` and `target` by name) instead of
  the bare serde form with raw payload fields under `"0".."3"`, which CSPR.cloud answered with an empty 500. `fetch`
  reads the node's JSON CSPR.cloud returns (`{"data": <TransactionV1>}`); the bare form is still accepted.
