### Fixed
- Livenet: a read right after a transaction shows that transaction's effects. The read used the node's latest
  state root, which could still be the block before the transaction's when the event stream reports the
  transaction before the node has its block. This happens when the event stream and the RPC node are different
  nodes, for example a validator's stream next to CSPR.cloud's RPC. On testnet, an `erc20-transfer` scenario
  printed the balances from before its own transfer. The first read after a transaction now uses the state root of
  the block named in the `TransactionProcessed` event, asking the node for that block for up to 30 seconds. If the
  node still doesn't have it, the read falls back to the latest state with a warning.
