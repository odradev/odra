### Added
- `odra-casper-signing`, feature `cspr-cloud`: `CsprCloudTransport`, a `SigningTransport` over the CSPR.cloud
  awaiting transaction API (#726). The first signer creates the awaiting transaction (a `TransactionV1` on
  `/awaiting-transactions`, a legacy `Deploy` on `/awaiting-deploys`), every other signer adds an approval, and
  CSPR.cloud sends the transaction to the network once the approvals reach the account's `deployment` threshold
  (so not for a key or threshold change when `key_management` is above `deployment`: it would fail);
  `wait_for_execution` reads how it ended from a node. Nothing CSPR.cloud returns is trusted: a fetched transaction
  must have the requested hash and verifying approvals. Blocking `ureq`, no async runtime, so cargo-odra can use it.
  The API needs a CSPR.cloud access token (not on the free tier). `examples/awaiting-testnet.sh` checks the API on
  Casper testnet with your own keys and token.
