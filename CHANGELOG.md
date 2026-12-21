# Changelog

Changelog for `odra`.

## [2.12.0] - 2026-12-11
### Added
- `odra-casper-signing`: collects the signatures of one Casper transaction made on several machines, for an
  account whose thresholds need more than one key (#725). The hash of a transaction does not cover its
  approvals, so every associated key signs the same transaction file on its own machine and the approvals are
  merged afterwards (`sign`, `merge`, which checks every signature and the 100-approval limit). An approval
  also travels as one line, `odra-sig:<v1|deploy>:<hash>:<public key>:<signature>` (`SignatureString`).
  `inspect` tells, against the account the transaction runs as, who signed with what weight, which signers
  are not associated keys (the node would reject it), how much weight is missing and whether it expired;
  an account manager transaction needs `key_management`, any other `deployment`. `decode_account_change`
  reads the change an account manager transaction makes from the transaction itself, so a signer reviews
  what they sign. `SigningTransport` is where a transaction is kept while it is signed; `FileTransport`
  keeps it in a directory. Only casper-types, no network code.
- `AccountChange::from_runtime_args` reads a change back from the account manager's arguments.
- `odra-casper-signing`, feature `cspr-cloud`: `CsprCloudTransport`, a `SigningTransport` over the CSPR.cloud
  awaiting transaction API (#726). The first signer creates the awaiting transaction (a `TransactionV1` on
  `/awaiting-transactions`, a legacy `Deploy` on `/awaiting-deploys`), every other signer adds an approval, and
  CSPR.cloud sends the transaction to the network once the approvals reach the account's `deployment` threshold
  (so not for a key or threshold change when `key_management` is above `deployment`: it would fail);
  `wait_for_execution` reads how it ended from a node. Nothing CSPR.cloud returns is trusted: a fetched transaction
  must have the requested hash and verifying approvals. Blocking `ureq`, no async runtime, so cargo-odra can use it.
  The API needs a CSPR.cloud access token (not on the free tier). `examples/awaiting-testnet.sh` checks the API on
  Casper testnet with your own keys and token.
- Livenet: `ODRA_CASPER_LIVENET_ACCOUNT=<account hash>` runs every transaction as that account, e.g. a multisig
  account, with an `AccountHash` initiator (#727). The loaded keys (`ODRA_CASPER_LIVENET_SECRET_KEY_PATH`,
  `ODRA_CASPER_LIVENET_KEY_n`) that are associated keys of the account sign it; a loaded key that is not is left out,
  since its signature would make the node reject the transaction, and a warning names its account hash.
  `env.caller()`, the address of a deployed contract and the result of a proxy call are read from that account.
  `CasperClient::signing_plan` tells which keys sign and whether their weight reaches the account's `deployment`
  threshold. When it does not, the transaction goes to the `SigningTransport` set with
  `CasperClient::set_signing_transport` (e.g. `odra-casper-signing`'s CSPR.cloud transport) with the longest TTL the
  node accepts (`transactions.max_ttl` of its chainspec, read once per client; 2 hours when the node does not tell),
  and the client waits until the node has executed it; without a transport it is refused before anything is sent.
  Without the variable nothing changes: the transaction is built, signed and sent as before.
- odra-cli: calls from a multisig account (#728). When the loaded keys do not reach the `deployment` threshold of
  the account set by `ODRA_CASPER_LIVENET_ACCOUNT`, `contract`, `transfer`, `deploy`, `upgrade` and `scenario` hand
  the transaction to a signing transport instead of refusing it: by default an awaiting transaction on CSPR.cloud
  (needs `CSPR_CLOUD_AUTH_TOKEN`, on `casper-test` and `casper`), or with the global `--offline <DIR>` a transaction
  file `DIR/<hash>.json`. The CLI prints the hash, the missing weight, the expiry and what the other signers run
  (`cargo odra tx sign`), waits until the node executes it and returns the result as before. A command hands at most
  one transaction to the transport: a second one stops it before it is sent.
- odra-cli: `ScenarioMetadata::SINGLE_TX` (default `false`). On a multisig account whose loaded keys do not reach
  `deployment`, only a scenario declaring it runs, with one transaction; any other is refused before it starts. The
  examples' `erc20-transfer` declares it (#728).
- Livenet: `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT=none|cspr-cloud|offline:<dir>` chooses the signing transport of a
  multisig account without code (`none`, the library's default, refuses such a transaction as before);
  `limit_signing_rounds` limits the transactions a process hands to it. CSPR.cloud needs the new `cspr-cloud` feature
  of `odra-casper-rpc-client` and `odra-casper-livenet-env` (odra-cli enables it) (#728).
- odra-cli: `config` shows the account and the signing transport (#728).
- `odra-wasm-client`: `OdraWasmClient.setNodeHeaders(headers)` and `setSpeculativeNodeHeaders(headers)` set the HTTP
  headers of every request to the node and to the speculative execution node, e.g.
  `{ Authorization: "<CSPR.cloud token>" }` or `{ Authorization: proxy.RpcDigestToken }` from CSPR.click's
  `getCsprCloudProxy()` (#927). So a page can read through CSPR.cloud (`https://node.testnet.cspr.cloud`,
  `https://node-specexec.testnet.cspr.cloud/rpc`) instead of the public odra.dev proxies. Each endpoint has its own
  headers, so a token is not sent to the other one; contract clients made earlier from the same client send them too.
  The requests go through the client's own HTTP client instead of `casper-client`'s, which cannot carry a header,
  with the same JSON-RPC bodies and the same `casper_client::Error`s.

### Changed
- **Can break a build:** `#[cfg(..)]` on `init` or `upgrade` is rejected with a message, as `#[odra(..)]` on
  them already is. They define how the contract is installed (its init and upgrade arguments, `call()`),
  which cannot follow a cfg; before, it compiled only with the cfg on. Put the cfg inside the function or on
  the module (#758).
- **Can break a build:** `CasperClientConfiguration` has two new fields, `account: Option<AccountHash>` (#727)
  and `signing_transport: SigningTransportConfig` (#728); a configuration written out field by field needs
  `account: None` and `signing_transport: Default::default()`.
- **Can break a build:** `#[cfg(..)]` on a field of a tuple variant of an `#[odra::odra_type]` enum
  (`Circle(#[cfg(..)] u32)`) is rejected with a message: its fields are read and written by position. Before, it
  compiled only with the cfg on. Give the variant named fields to put one behind a cfg (#764).
- `odra-storage-reader` is published to crates.io with the other crates (`release-odra.sh`), so a frontend can
  build it with `wasm-pack` from a released version instead of an Odra checkout. Its crates.io page shows the
  crate's own README (#931).
- `odra-cli`: every amount takes the same notation (#926). A plain whole number is taken as it is (motes for a CSPR
  amount), and `X.Y cspr` (`20cspr`, `2.5 cspr`, any case) is CSPR converted to motes. This now holds for arguments of
  every unsigned integer type from `U32` up (`U32`, `U64`, `U128`, `U256`, `U512`, also struct fields, list elements
  and `some:<value>`), not only for `--gas` and `--attached_value`, so `--amount 20cspr` works for a `U512` or a
  `U256` argument. The help and `inspect` show such a type as e.g. `DECIMAL|<X.Y>cspr`. A decimal without the suffix
  (`--gas 2.5`), which `--gas` and `--attached_value` used to read as CSPR, is refused with a hint to add `cspr`;
  a whole number of motes in `--attached_value` may now exceed `u64`.
- `odra-cli`: the default signing transport depends on the chain. It is `cspr-cloud` only on `casper-test` and
  `casper`, the chains CSPR.cloud serves, and `none` on any other chain, e.g. NCTL. There, a transaction that
  needs other signatures is refused with a hint to `--offline <dir>`, where before it failed with a CSPR.cloud
  error. A transport set in `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT` is kept, and `config` warns when it is
  `cspr-cloud` on another chain. `SigningTransportConfig::default_for_chain` and `cspr_cloud_serves` are new in
  `odra-casper-livenet-env` (#938).

### Fixed
- **Can break a build:** the macros read an entry point's mutability from the receiver's reference, not
  from a `mut` binding of it (#736). `self: &mut Self` was taken as read-only and did not compile
  (`cannot borrow as mutable` on `#[odra::module]`); now it is `&mut self`. `mut self: &Self` was taken as
  mutable: its `HostRef` method took `&mut self` and had `<x>_no_ret` variants, the schema and the contract
  def said `is_mutable: true` and livenet sent a deploy for it; now it is `&self`, and code calling its
  `_no_ret` variants no longer builds. `#[odra(offchain)]` now accepts `mut self: &Self` and rejects
  `self: &mut Self`.
- **Can break a build:** the schema of an `#[odra::odra_type]` enum with data gives each variant the tag
  its value is serialized with, its position. It gave the Rust discriminant, so `Circle(u32) = 5` under
  `#[repr(u8)]` was listed as `5` and written as `1`. The bytes do not change; the schema of such an enum
  with explicit discriminants does, so a committed schema or a client generated from it is out of date (#733).
- **Can break a build:** the schema of an `#[odra::odra_type]` enum with data lists the custom types its
  variants' fields use, as the schema of a struct lists those of its fields; a contract schema had
  `Paint::Solid(Color)` without `Color`. A type in a variant field now has to implement `SchemaCustomTypes`,
  as a struct field's type does: Odra types and the built-in types do (#734).
- **Can break a build:** `Erc721Base::transfer` is split in two. `Erc721Base::transfer_from_owner` reverts with
  `NotAnOwnerOrApproved` when `from` is not the owner of the token, and `transfer_from`, `safe_transfer_from` and
  `safe_transfer_from_with_data` go through it. `Erc721Base::raw_transfer` moves the token without that check, as
  `transfer` did, for modules that check ownership themselves. Before, a caller allowed to move a token could name
  any account as `from`: the token moved, but the balance of `from` went down instead of the owner's, which
  corrupted balances and made later transfers and burns of that account's tokens fail with an arithmetic
  overflow. Deployed contracts that are upgraded now revert on such calls, as ERC-721 and `Cep95` require. Code
  that called `Erc721Base::transfer` calls `transfer_from_owner` (or `raw_transfer` to keep the old behaviour)
  (#785).
- **Can break a build:** `#[odra::odra_type]` rejects a unit enum variant whose discriminant is over 255. A
  unit enum is serialized as one byte, and such a discriminant was truncated to it, so `A = 300` was written
  as `44` and read back as whichever variant came first with that byte (#732). `#[odra::odra_error]` keeps
  its `u16` codes (up to 64534).
- **Can break a build:** a user error code is from 0 to 64534. 64535 is `ExecutionError::MaxUserError`, but
  `OdraError::user` accepted it as a user code, so a contract error 64535 and Odra's `MaxUserError` had one code
  and `ExecutionError::from_code` read it as `MaxUserError`. `OdraError::user` now gives `UserErrorTooHigh`
  (64536) for every code from 64535 up, and `#[odra::odra_error]` rejects a variant whose code, written or
  implied, is 64535 or more: such a variant always reverted with `UserErrorTooHigh` instead of its own code (#835).
- **Can break a build:** a factory no longer installs a child under a name that is taken. `new_contract`
  reverts with `ExecutionError::CannotOverrideKeys` when the name is already a named key of the factory
  (another child, the child's `<name>_access_token`, or the factory's own `state` and `__events*` keys),
  and when it is reserved: empty, starting with `__` or ending with `_access_token`. Before, anyone could
  call `new_contract` with the name of an existing child: the name and the access URef moved to the new
  child, `upgrade_child_contract` upgraded the new child instead, and the first child could no longer be
  upgraded through the factory; a child named `state` replaced the factory's own `state` key. The
  factory's wasm now ignores the `odra_cfg_*` arguments of a `new_contract` call (the key is the
  `contract_name`, the child is upgradable, no override), so a caller cannot ask for an override either;
  the generated ref and `odra-cli` send `odra_cfg_allow_key_override = false`, which a factory built with
  an earlier Odra still reads. A deployed factory gets the check when it is upgraded to a wasm built with
  this version. OdraVM refuses the same names (#939).
- The `odra::named_keys` macros need nothing but the `odra` dependency. `base64_encoded_key_value_storage!`
  expanded to `use base64::...`, so the calling crate had to depend on `base64` itself; it now encodes the key with
  the new `odra::utils::base64_encode` (the same standard encoding, so the dictionary keys do not change). The
  macros no longer need `use odra::prelude::*` for `String` and `UnwrapOrRevert`, nor `Module` for `env()`, and the
  4-argument `compound_key_value_storage!` no longer needs the macro imported by name. `odra-modules` drops its
  `base64` dependency (#837).
- `Self` in an entry point's argument or return type means the module in the code generated from it too. In the
  contract and host refs it meant the ref, and in the generated functions outside an impl it did not resolve, so
  `pub fn get(&self) -> [u8; Self::LEN]` failed with "no associated item named `LEN` found for struct
  `TokenContractRef`" and "`Self` is only available in impls". `Self` in an `#[odra::external_contract]` signature,
  which has no module to stand for, is reported on the type (#759).
- `Ownable2Step::renounce_ownership` clears the pending owner. Before, an owner who started a transfer and then
  renounced left the pending owner set, and that account could still call `accept_ownership` and take over a
  contract that was meant to have no owner. It now reverts with `CallerNotTheNewOwner`, as in OpenZeppelin's
  `Ownable2Step` (#774).
- OdraVM: a transfer of CSPR to an account it has no balance for (any account but the 20 default ones) creates
  that account with the transferred amount, as Casper does for a new account. It used to debit the sender, keep
  the debit and fail with `BalanceExceeded`, so `HostEnv::transfer` lost the tokens. A failed transfer now changes
  no balance and returns its cause: `BalanceExceeded` when the sender is short of funds, `InvalidContractAddress`
  when a contract sends to a contract OdraVM does not know (#777).
- CasperVM, to match OdraVM: `balance_of` an account that does not exist yet returns zero instead of panicking, and
  a native transfer of more than the sender holds fails with `VmError::BalanceExceeded` instead of
  `VmError::Other("Casper EngineStateError: Transfer error: Insufficient funds")` (#777).
- An entry point or an argument named with a raw identifier (`pub fn r#type(&self, r#in: u32)`) is named
  without the `r#` (`type`, `in`) in the contract's entry points, its schema, the contract and host refs
  and the deployer, as its wasm export already was. The entry point was registered as `r#type`, so the
  contract failed to install on Casper (`Function not found: r#type`), and an argument named `r#in` made
  `#[odra::module]` panic (`"r#in" is not a valid identifier`). `#[derive(IntoRuntimeArgs)]` names the
  argument of a field `r#in` `in` too. A raw name is also the same name for the function kinds and the
  checks: `r#init` is the constructor, `r#env` is reserved (#757).
- `HostEnv::get_event::<T>` and `get_native_event::<T>` (and `HostRef::get_event`) check the name of the stored
  event: an event of another type returns `EventError::UnexpectedType(<its name>)`. They used to parse any event
  with the same fields as `T`, so a `Burn` read as `Withdrawal` and a test asserting `Paused` passed after
  `Unpaused`. Such tests now fail. `get_native_event` also returns `EventError::Formatting` for trailing bytes,
  like `get_event` (#827).
- `odra-build` reads an `Odra.toml` `fqn` with a trailing comment (`fqn = "odra_modules::erc20::Erc20" # erc20`)
  or in single quotes (`fqn = 'odra_modules::erc20::Erc20'`) as the bare path. The comment or the quotes used
  to be part of the name, so the contract was not linked by `odra::link_contract_crates!()` (single quotes)
  and a wasm build without its schema did not warn that the schema was missing (#773).
- `odra-build` finds the `[lib]` section of a manifest whose header has a trailing comment (`[lib] # the library`)
  or spaces inside the brackets (`[ lib ]`). It used to miss it and build the `odra_module` cfg from the package
  name instead of the library name, so with `ODRA_BUILD_PROTOCOL=2` the module of a crate with
  `[lib] name = ".."` was not selected (#779).
- `Erc721Token::mint` emits `Transfer { from: None, to: Some(to), token_id }`, as ERC-721 requires and as `burn`
  already does the other way round. Before, a mint emitted no event, so indexers that follow `Transfer` missed
  every minted token. Deployed contracts that are upgraded emit one more event per mint (#789).
- `odra-bdd`: `utils::to_motes` reads an amount the same way as `{cspr_amount}`, through
  `TokenAmount::<9>::from_str`. It cut off nothing past the ninth decimal, so `0.1234567891` was read as
  1234567891 motes (1.23 CSPR) instead of 123456789, and it panicked on `.5`, `1.` and a whole part above
  `u64::MAX` (#786).
- `odra-bdd`: `CSPRAmount::from_str` (`{cspr_amount}`) reads an amount above `u128::MAX` motes instead of
  panicking, and `TokenAmount::from_str` returns an error for an amount that does not fit in a `U256` instead of
  panicking on the multiplication (#791).
- `odra-bdd`: the step parameters accept only what they can read. `{cspr_amount}` no longer matches
  `roughly 5 Motes` or `2.5 Motes`, which matched and then failed to parse (#795), and a token amount or
  `{cspr_amount}` reads `roughly` followed by any whitespace, such as a tab, as its regex allows (#799).
- `odra-bdd`: comparing a `CSPRAmount` or `TokenAmount` built with `new` and a precision above its decimals no
  longer panics; such a precision means full precision (#804).
- `HostEnv::set_captures_events(true)` after `set_captures_events(false)` starts every contract the host knows
  from the events it has at that moment. A contract known before capturing went off kept its old counters, so
  the events of the calls made while capturing was off showed up in the `last_call()` of the next call (#829).
- `List::get` returns `None` for an index at or past `len()`, and `get_or_default` the default. After `pop` it
  returned the popped value, which stays in the storage until the next `push` overwrites it. The storage layout
  does not change; `get` reads the length too (#828).
- `Address::try_from(&[u8; 33])` rejects a zero contract package hash (`[1, 0, …, 0]`) with `ZeroAddress`, as it
  did a zero account. It compared all 33 bytes, the key tag included, so only the zero account was caught (#831).
- `Address::from_str` (and so serde and the wasm client's `new Address(..)`) reads the forms an `Address`
  writes itself in: `account-hash-` and `hash-` (`to_string`, serde) and now also `entity-account-` and
  `contract-package-` (`to_formatted_string`). Before, `to_formatted_string` did not parse back, nor did the wasm
  client's `Address.value`. Other forms (`package-`, `contract-package-wasm`, `entity-contract-`, ...) are still
  rejected by `from_str` (#805).
- `Address::new` checks the prefix. It read the kind of address from the length alone, so any string of the right
  length ending in 64 hex digits was accepted (`"account_hash-01…01"` was an account). It now accepts
  `account-hash-` and `entity-account-` (an account), `hash-`, `contract-package-`, `package-` and
  `contract-package-wasm` (a contract), and returns `AddressCreationFailed` for any other prefix (#832).
- Livenet: a direct contract call (`HostEnv::raw_call_contract(.., use_proxy = false)` or
  `CasperClient::deploy_entrypoint_call`) pays the gas set with `set_gas`, nothing more. A call that attached a
  value used to add the value to the payment limit, so the value was charged as payment and never reached the
  contract, and a value above `u64::MAX` motes panicked. Such a call now fails with
  `LivenetError::ExecutionError` (`VmError::Other` through `HostEnv`) before anything is sent; send a value
  through the proxy (`HostEnv::call_contract` does). Calls without a value pay the same as before (#784).
- `#[cfg(..)]` on an entry point applies to everything `#[odra::module]` generates for it: its exec part, its
  wasm export and its entry in `entry_points()`, the deployer's entry point list and dispatch arm,
  `HasEntrypoints`, the schema entry points and the custom types of its arguments and return type. Only the
  contract and host refs had it, so with the cfg off the module did not compile (the generated code called a
  function that did not exist) (#758).
- `odra-wasm-client`: signing with CSPR.click reads what CSPR.click returns. `signMessage` (and the internal
  `sign_transaction`) never awaited the wallet's promise and read the promise object itself, so they failed
  with `missing field cancelled`; a `signature` that comes through as a `Uint8Array` or `null` is read too,
  and a `transaction` of an unknown shape is left out instead of failing the result. `sign_transaction` adds
  the approval from `signatureHex` with the algorithm tag of the signer's key in front (CSPR.click returns
  the 64 bytes without it); it used to read the signature bytes as UTF-8 text, which gave an empty
  signature. A result with an `error` or without a signature is an error (#810).
- `odra-wasm-client`: the error of a failed `switchAccount` call reads `[switchAccount]: ...`, with the closing
  bracket, like the other CSPR.click calls (#823).
- `odra-wasm-client`: a call to an address that is not a contract (an account) fails with
  `Address is not a contract package hash: ...` (`ClientError::InvalidContractAddress`), as the proxy calls
  already did. It said `Invalid account address: ...`, naming the contract address as a bad account (#814).
- Livenet: the client connects to the node's event stream before it sends a transaction, as
  `TransactionWatcher::start_watching` documented. The connection used to be opened only after the transaction
  was sent, so a transaction the node processed before the stream was open had its `TransactionProcessed` event
  missed, and the call failed with "Timeout waiting for transaction to be processed." after 120 s although the
  transaction succeeded (#776). Changed behaviour: when the stream cannot be opened (a wrong or unreachable
  `ODRA_CASPER_LIVENET_EVENTS_URL`) or does not open within 30 s, the transaction is no longer sent; the call
  fails at once with a `ClientError` ("Error connecting to event stream: ..." or "Timeout connecting to event
  stream.").
- `odra-schema` codec: `decode` of a `ByteArray(n)` from fewer than `n` bytes returns
  `Error::Deserialization` instead of panicking, so odra-cli and odra-storage-reader no longer crash on
  truncated or mis-typed bytes (#844).
- `odra-schema`: `resolve_storage` refuses a key of a UTF-8 dictionary that has bytes after the string
  (`InvalidKey`, "expected a string"). It used the string and ignored the rest, so a key of another type
  could resolve to a dictionary item (#847).
- `odra-schema` codec: `decode_event` requires the `event_` prefix of an event name and returns
  `Error::InvalidEventType` with the whole name without it. It cut the first six bytes off any name, so a name
  shorter than six bytes (or with a multi-byte character across the sixth byte) panicked and `xyzabcTransfer`
  was decoded as a `Transfer` event (#845).
- An entry point named like a function the host ref generates for another one (`try_transfer` next to
  `transfer`, `swap_no_ret` or `try_swap_no_ret` next to a `swap` that takes `&mut self` and returns a value,
  or two generated names that meet, like `try_swap_no_ret` of `try_swap` and of `swap_no_ret`) is reported by
  the macro on that function's name. It never compiled: rustc reported a duplicate definition on the macro
  attribute and pointed at the other function (#735).
- `odra-casper-account-manager`: `plan` counts the keys before the removals, as the wasm applies them (it adds
  every key first). On an account with the maximum number of keys, a change that adds one key and removes
  another was accepted by `plan` and then reverted on chain with `MaxKeysLimit`; `plan` now rejects it with
  `TooManyKeys` (#775).
- `odra-schema` codec: `decode` of an enum with data decodes the fields of the variant after its tag, as an
  object with the variant's name as its only key (`{"Circle": "7"}`, `{"Dot": {"at": {...}}}`); a unit variant
  is still its name. It returned the variant's name only and left the fields in the input, so the struct
  members, list items or map entries after it were read from the wrong bytes (#850).
- `odra-schema` codec: `decode` of an enum whose schema has a variant discriminant over 255 returns a
  `Decoding` error naming the variant. The tag is one byte on the wire, so such a variant could never be
  matched, and its low byte could match another variant. `#[odra::odra_type]` rejects such a discriminant
  at compile time (#732) (#846).
- OdraVM: an undelegation that leaves less than the validator's minimum delegation takes the whole delegation
  out of the validator's stake, as the Casper auction does. It used to return the rest but lower the stake only by
  the requested amount, so the validator kept stake no delegation backed: `get_validator_info` reported it and
  it diluted every later auction reward. The delegation now comes back in one transfer after the unbonding
  delay, and a full undelegation no longer queues an extra zero-amount transfer (#781).
- `odra-storage-reader`: `decode` and `decodeRaw` unwrap a `List<U8>` dictionary item from `Bytes` only in
  Odra's `state` dictionary. Named dictionaries (CEP-18's, or one a layout declares with
  `odra::schema::dictionary`) store plain values, so a `Vec<u8>`/`Bytes` item there lost its length prefix:
  `decode` failed and `decodeRaw` returned the bytes without it (#782).
- Livenet: `HostEnv::delegated_amount(account, validator)` (`CasperClient::delegated_amount`) reads the stake an
  account delegated with its public key, as `casper-client` and wallets delegate (`BidAddr::DelegatedAccount`).
  It read the delegation of the account's main purse (`BidAddr::DelegatedPurse`), so an account delegator read
  zero. A contract still reads the delegation of its main purse, the way `ContractEnv::delegate` delegates
  (#792).
- `odra-wasm-client-builder`: a client generated from a single schema file has its `<Contract>Errors` enum, as one
  generated from a directory of schemas already had (#794).
- The client `cargo odra generate-client` writes takes its `Address`, `U128`, `U256`, `U512`, `URef`,
  `PublicKey` and custom struct arguments by reference, the `<Contract>WasmClient` constructor its address too.
  Taken by value, wasm-bindgen moved the object into the call and freed it, so a page that used the same
  `Address` for a second call, or read its `.value` after the first, stopped with `null pointer passed to
  rust`. Callers keep their objects now; nothing changes in the TypeScript signatures or in how a page calls
  the client. Regenerate the client (`cargo odra generate-client`) to get it (#730).
- `#[odra::module]` on a struct compiles without the `Module` trait in scope: the generated `impl` names
  `odra::module::Module` by its full path, as the rest of the generated code names the prelude's items since #403.
  A crate without `use odra::prelude::*` failed with ``cannot find trait `Module` in this scope`` on every module
  struct, and so on every `odra::named_keys` macro (#838).
- `odra-wasm-client-builder`: the client generated for a payable entry point no longer puts `attached_value`
  into the contract's own arguments. The amount goes only to the proxy caller, which passes it to the contract
  in `__cargo_purse`; the contract used to receive an extra `attached_value` argument it ignored. An entry
  point is payable when the schema says `is_payable` or lists a `__cargo_purse` argument; before, only the
  argument counted, so a schema with `is_payable` alone gave a plain call with no `attachedValue`. The
  generated JS API of payable entry points is unchanged (#778).
- Livenet: `CSPR_CLOUD_AUTH_TOKEN` is sent. It was read and never used, so CSPR.cloud nodes
  (`https://node.cspr.cloud`, `https://node.testnet.cspr.cloud`) answered every request with
  `401 authorization is not provided`, token or not. When it is set, every JSON-RPC request and the
  event stream now carry the header `authorization: <token>`; without it, no such header (#903).
  On the wire the requests are otherwise the same: the client sends them through its own HTTP
  client instead of `casper-client`'s, which cannot carry a header, with the same JSON-RPC bodies
  and the same `casper_client::Error`s. A token that is not a valid header value is refused by
  `CasperClientConfiguration::from_env`; `CasperClient::new` and `TransactionWatcher::new` panic on one.
- `Erc721Base::exists` is false for a burned token. `Erc721Token::burn` leaves `owners[id]` set to `None`, and
  `exists` only checked that the entry was there, so a burned id still existed: `get_approved` returned
  `Ok(None)` instead of reverting with `InvalidTokenId`, and minting the id again reverted with
  `TokenAlreadyExists`. A burned id now behaves like one never minted, as in OpenZeppelin and `Cep95`: every call
  on it reverts with `InvalidTokenId` and it can be minted again. In a deployed contract that is upgraded, ids
  burned before the upgrade become mintable again (#793).
- `ContractEnv::verify_signature` rejects a signature with bytes after it. It read the signature with
  `Signature::from_bytes` and dropped the remainder, so a valid signature with any bytes appended still verified
  and returned `true`. The signature now has to be exactly one serialized `Signature` (the tag byte and the
  signature bytes); anything left over reverts with `CouldNotDeserializeSignature`, like a signature that is too
  short or has an unknown tag. This also applies to `Cep2612::permit` and the `Cep3009` authorizations, which call
  it. A caller that passed a signature with extra bytes after it, and relied on it verifying, now gets the revert
  and has to pass the signature alone (#915).
- `odra-casper-signing`, feature `cspr-cloud`: `CsprCloudTransport` sends a `TransactionV1` to
  `/awaiting-transactions` in the node's JSON (`args`, `entry_point`, `scheduling` and `target` by name) instead of
  the bare serde form with raw payload fields under `"0".."3"`, which CSPR.cloud answered with an empty 500. `fetch`
  reads the node's JSON CSPR.cloud returns (`{"data": <TransactionV1>}`); the bare form is still accepted (#919).
- `odra-casper-signing`: a transaction file is written without the `parsed` field of its `CLValue`s and read with or
  without it, and so is a transaction fetched from CSPR.cloud. casper-types writes `parsed` only with its
  `json-schema` feature (on in odra-cli through casper-client) and refuses it without that feature (cargo-odra), so a
  file written by odra-cli could not be signed with `cargo odra tx sign`. The field is not part of the hash (#728).
- `odra-schema` codec: decoding a list or map whose length prefix is larger than the bytes left is an
  error. `decode` reserved memory for the declared length before reading any item, so a list of
  `u32::MAX` items in a few bytes aborted the process on a failed allocation, and a list or map of `()`
  items looped over the declared length (#914).
- `odra-storage-reader`: `decode` returns a `Decode` error ("N bytes left after the value", with the raw bytes)
  when the value does not use all the stored bytes. It returned the value and dropped the rest, so a field read
  with the wrong type (an outdated schema file, say) showed a plausible value instead of an error: a `U8` with
  the bytes `0203` read as `2`. Values that decoded with bytes left over now fail; `decodeRaw` is unchanged
  (#780).
- `odra_bdd::run`: the doc said it exits the process. It panics with a summary when a step failed or has no
  definition, or a feature file could not be parsed, and returns otherwise, so code after `run(...)` runs only
  when every scenario passed (#809).
- `Cep18AllowancesStorage::subtract` reverts with `ExecutionError::SubtractionOverflow` when the allowance would go
  below zero, like the balance and total supply storages. It reported `AdditionOverflow` (#797).
- Livenet, `odra-casper-rpc-client` and `odra-wasm-client`: the balance of a contract that has not moved CSPR yet is
  zero instead of an error (#925). Odra creates a contract's `__contract_main_purse` the first time it needs one,
  and until then `ContractEnv::self_balance` in a livenet getter and `HostEnv::balance_of` of the contract panicked
  with `Contract missing __contract_main_purse named key`, and the wasm client's `getBalance` rejected; on chain
  `self_balance` answers 0. An address that does not exist on chain is still an error, and `get_main_purse` still
  reports the missing purse.
- `#[cfg(..)]` on a field of a module applies to everything `#[odra::module]` generates for it: its instance
  in `Module::new`, its storage layout entry, and the events, errors and schema custom types read from its
  type. Only the struct had it, so with the cfg off the module did not compile. A field behind a cfg keeps its
  storage index, so the fields after it keep theirs with the cfg on or off (#763).
- `odra-cli` and `odra-storage-reader` (the `odra-schema` codec) read hex with an odd number of digits with a
  leading zero, as they already did for a `u8`: a byte array given as `0x1` is `0x01` repeated, `0xabc` is
  `0x0abc`. The digits used to be written twice, so `0x1` was `0x11` and `0xabc` was `0xabcabc`. An argument or a
  storage key written that way now gives other bytes (#839).
- `odra-wasm-client-builder`: `generate_wasm_client_code` returns the new `Error::CommandFailed` when `cargo fmt`
  or `wasm-pack build` exits with an error. It only checked that the command started, so a client whose generated
  code did not compile still returned `Ok`, and `cargo odra generate-client` reported success without a built
  `pkg-web`. Such a build now fails, and so does one where `cargo fmt` fails (e.g. `rustfmt` is not installed)
  (#798).
- OdraVM: `get_validator_info(..).staked_amount` is the validator's own stake, without the delegations to it, as on
  Casper. Delegating and undelegating no longer change it; the auction rewards are still split by the validator's own
  stake plus its delegations (#917).
- OdraVM: undelegating more than the delegation unbonds the whole delegation, as the Casper auction caps the amount. It
  panicked. Undelegating without a delegation reverts with the error CasperVM reports for the auction's
  `DelegatorNotFound` instead of panicking (#917).
- CasperVM: `HostEnv::delegated_amount(delegator, validator)` returns the delegation of `delegator`. It returned the
  first delegation to `validator`, whoever made it (#917).
- Livenet: a read right after a transaction shows that transaction's effects. The read used the node's latest
  state root, which could still be the block before the transaction's when the event stream reports the
  transaction before the node has its block. This happens when the event stream and the RPC node are different
  nodes, for example a validator's stream next to CSPR.cloud's RPC. On testnet, an `erc20-transfer` scenario
  printed the balances from before its own transfer. The first read after a transaction now uses the state root of
  the block named in the `TransactionProcessed` event, asking the node for that block for up to 30 seconds. If the
  node still doesn't have it, the read falls back to the latest state with a warning (#937).
- `odra-casper-rpc-client`: an events stream from another network than the node (e.g. a mainnet
  `ODRA_CASPER_LIVENET_EVENTS_URL` next to a testnet node) used to keep a transaction waiting until its timeout,
  and with a signing transport that is the TTL, up to 2 hours. Now it fails at the first block of the stream:
  the watcher asks the node for the block at that height (`chain_get_block`). If the node's block there has
  another hash, the error names both URLs. If the node still has no block there after 2 minutes, it fails too (#938).
- `#[cfg(..)]` on a named field of an `#[odra::odra_type]` struct or enum variant applies to everything the macro
  generates for it: `FromBytes`, `ToBytes` (with `serialized_length`) and the schema (its member and the custom
  types of its type). Only the type had it, so with the cfg off the type did not compile. With the cfg on the
  bytes are the same as before; with it off the field takes no bytes, so the same type has a different wire
  format in builds with different cfgs (features): a contract and its clients must agree on them (#764).
- `odra-cli` and `odra-storage-reader` (the `odra-schema` codec) check the length of a byte array given as hex
  items: `0x0102,0x03,0x04,0x05` for a `[u8; 4]` is four items but five bytes, and is now rejected with
  `Format::InvalidLength`. It used to give the five bytes, which the contract then rejected or misread (#841).
- `odra-cli`: `--gas` above `u64::MAX` motes (e.g. `20000000000 cspr`) is rejected with a validation error,
  "Gas must be at most 18446744073.709551615 CSPR", instead of panicking (#851).
- Payable calls: a balance found in the cargo purse before a payable call (an account's
  `__cargo_purse`, a contract's `__contract_cargo_purse`) is moved back to the main purse. Before,
  the proxy caller refused the call (`ApiError::Unhandled`), and from a contract the balance reached
  the callee on top of the attached amount. The callee now gets exactly the attached amount (#941).
- `odra-cli` and `odra-storage-reader` (the `odra-schema` codec) write a map given as text (`2=5,1=6`) as
  `BTreeMap::to_bytes` does: sorted by the keys' order (`Ord`, not their bytes, so `256` comes after `2` and `"aa"`
  before `"b"`), each key once. The entries were written in the order they were typed. A contract reads the same
  map either way, but a `Mapping` key that is a map hashed to another storage key than the contract's, so the
  lookup missed. Changed behaviour: a key written twice (`1=5,1=6`, also `1` and `0x01`) is
  `Error::InvalidMap`; it used to be sent twice and the contract kept the last value (#840).

## [2.11.0]
### Added
- `odra-casper-account-manager`: session code that changes a Casper account's multisig configuration, its
  associated keys, their weights and the `deployment` and `key_management` thresholds, in one transaction
  (`ACCOUNT_MANAGER_WASM`, built from `odra-casper/account-manager-wasm` by `just build-proxy-callers`). It
  finds an order of the engine calls that never trips the thresholds on the way, so a single key can set up a
  2-of-2 account, or a 2-of-2 account go back to one key, at once. `plan` checks a change against the
  account's current configuration before it is sent: it returns the configuration after it with warnings (an
  own key removed, own keys below a threshold, no spare key-management weight, more signatures needed), or the
  error the node would reject it with (a threshold above the total weight, `deployment` above
  `key_management`, too many keys, ...). Every failure of the wasm reverts with its own `Error` code (#723).
- `odra::link_contract_crates!()` links the dependency crates that `Odra.toml` lists contracts of
  (`fqn = "odra_modules::erc20::Erc20"`) into `bin/build_contract.rs` and `bin/build_schema.rs`, so listing such a
  contract no longer needs a hand-written `use odra_modules;` in both (cargo-odra #110). `odra_build::build()`
  writes the `extern crate` items it expands to. The templates call it; add the line to the binaries of an
  existing project to use it. Optional and target-specific dependencies still need the `use`.
- `odra_bdd::token_amount!(pub Tokens, "tokens", 18)` defines a step parameter for an amount of a token with
  the given number of decimals: `{tokens}` reads `2.5` and `roughly 2.5` as 2.5 × 10¹⁸, without floats. It
  replaces a hand-written newtype over `TokenAmount<DECIMALS>` with its `Parameter`, `FromStr`, `Deref` and
  `From<U256>`.

### Changed
- The macros report a mistake in Odra's terms, on the token that is wrong, where rustc used to report what the
  generated code could not do with it (#693): generic parameters, lifetimes or a `where` clause on a module,
  its impl block, an entry point, an Odra type, an error enum, an event or an external contract; an entry
  point without `self`, with `self` by value, `async`, `unsafe` or `extern`, with an `impl Trait`, `&mut T` or
  `&str` argument; a `#[odra::module(..)]` argument without its value or with a value of the wrong shape;
  `#[odra(..)]` on a field, a variant, the struct, the impl block or an associated item; a `delegate!` block
  that does not read `to self.<field> { fn ..; }`, another macro in a module impl, and an entry point written
  and delegated under one name; an external contract trait with arguments, supertraits, associated items,
  a function body, a `pub fn` or an `#[odra(offchain)]` function; `#[odra::module]` or `#[odra::factory]`
  on a trait, which never compiled. A field that is not a storage component, a `SubModule` of a non-module
  and an impl block whose struct has no `#[odra::module]` say so; an entry point whose return type cannot
  be read back is reported on that type.
- **Can break a build:** of the above, these were accepted and silently did something else: an entry point
  taking `self` by value or declared `extern` (called as `&self`), a `delegate!` or external contract
  function with a body (the body was dropped), an external contract trait with supertraits (the generated refs
  do not implement them) and `#[odra(offchain)]` in an external contract (the flag was ignored).
- **Can break a build:** `odra-bdd` no longer has `USDCAmount` and `WrappedCSPRAmount` (`{usdc}`, `{wcspr}`), two
  particular tokens in a library for any contract. `odra_bdd::token_amount!(pub USDCAmount, "usdc", 6);` and
  `odra_bdd::token_amount!(pub WrappedCSPRAmount, "wcspr", 9);` in the project's tests define them again, with
  the same names, so the steps that use them stay as they are.
- **Can break a build:** `#[odra(payable)]`, `#[odra(non_reentrant)]` and `#[odra(offchain)]` on a function that
  is not an entry point (not `pub` in a module impl) are compile errors (#686). They were accepted and did
  nothing: a `non_reentrant` helper was not guarded. Make the function `pub` or remove the attribute.
- **Can break a build:** generating the schema of a contract (`cargo odra schema`, `cargo odra build`) fails when
  two errors of its modules share a code, naming the code and both errors (#684). A failed call reports only the
  code, so such errors cannot be told apart. An error enum reached through several modules counts once. Give
  each error of a contract its own discriminant.
- `cargo odra build`, `schema` and `test -b casper` no longer rebuild the crates that do not define the
  contract being built, such as `odra-modules` in a project that depends on it (#685): about 2 s less per
  contract in the examples (7.3 s to 5.1 s). Needs `cargo-odra` 0.2.1, which names the module in a variable of
  the crate that defines it (`ODRA_MODULE__my_token=Token`) and sets `ODRA_BUILD_PROTOCOL=2`; `odra_build::build()`
  then watches that variable instead of `ODRA_MODULE`. In the other crates the `odra_module` cfg is `"_"`, the
  same for every contract. A build with `ODRA_MODULE` alone (an older `cargo-odra`, a manual build) works as
  before, and so do the `bin/build_schema.rs` and `bin/build_contract.rs` of existing projects.

### Fixed
- **Can fail a build that passed:** `odra_bdd::run` fails the test run when a step fails or has no definition;
  it reported them and exited with success. It runs one scenario at a time and takes the arguments of
  `cargo test`: `cargo test --test bdd -- "highest bidder"` runs the scenarios whose name, or whose feature's
  name, contains the text, and `-- --nocapture` no longer ends in `unexpected argument`.
- `odra-bdd`: a step can have a parameter after a fractional `{cspr_amount}` or token amount
  (`Alice sends 2.5 CSPR to Bob`): the next parameter received `.5`. Reading a CSPR balance that was never set
  names the account instead of failing on `unwrap`; `Account` is `Debug`, `Clone` and `Copy`.
- `odra-wasm-client`: a getter that reads a mapping nobody has written to yet (`balance_of` before the first
  transfer, `owner_of` before the first mint) crashed the client with `RuntimeError: unreachable` and its promise
  never settled. The first read creates the dictionary, and the client took that write for the result of the
  call. It now reads the value stored under the proxy caller's `__result` key, and a call without a result is an
  error instead of a panic.
- `odra-wasm-client`: every transaction sent from a page was rejected by a Casper 2.2.4 node (testnet) with
  `Invalid transaction` (-32016, "invalid pricing mode"). The client set a gas price tolerance of 5 where the
  network's maximum gas price is 1. It sets 1, as the livenet client does.
- `odra-wasm-client`: `WASM_CLIENT_SK`, the key the client signs its read calls with, may be a PEM as it is in
  the key file. Only its first line reached the build (a cargo directive ends at a line break), so every read
  failed with `Invalid secret key` unless the PEM was put on one line by hand.
- The `cep95` template guards its entry points: only the owner of the contract (the deployer) mints and only the
  owner of a token burns it. `mint` and `burn` called `raw_mint`/`raw_burn` directly, so anyone could mint and
  burn any token of a project generated from the template; the comments said otherwise. The `mint_and_burn`
  scenario mints to the caller and sets enough gas for a livenet.
- `odra-cli` writes the `last_updated` timestamp of the contracts file with `jiff` instead of `chrono`, which
  is unmaintained (RUSTSEC-2026-0543); the value stays RFC 3339 in whole seconds. `humantime` is flagged by the
  same announcement (RUSTSEC-2026-0542) but comes with the casper stack, so `deny.toml` accepts it until that
  stack drops it.
- The `tlw` scenario of the examples' `odra_cli` ran out of gas unless the account had made a payable call
  before (#687): the first call an account makes through the proxy caller also creates its purse there and costs
  6.53 CSPR, more than the 4 CSPR limit; the calls after it cost 3.69 CSPR. The deposit gets 10 CSPR. The `Cep18`
  deploy of the same binary used 287.6 of its 300 CSPR and gets 400.
- `odra-casper-rpc-client` and `odra-casper-test-vm` embed the 41 KB proxy caller of #648 (#714). They still
  carried the 184 KB one, so a payable call sent to a live network was too large for any wasm lane but the
  largest. `just build-proxy-callers` now writes every copy and `just check-lint` fails when one differs.

## [2.10.1]
### Fixed
- `DappRegistryBase::init` stores `__dapp->contracts` and `__dapp->registrars` as empty lists. Until the
  first `add_dapp_contract` the dictionary held no item, so a freshly installed or upgraded registry
  could not be told from a member contract by reading the chain. A registry that already has the lists
  keeps them.

## [2.10.0]
### Added
- OdraCLI `upgrade` command: `upgrade <Contract> --gas <amount> [--<upgrade args>]` upgrades a contract from the
  contracts file with its wasm, calling its `upgrade` entry point with the given arguments, without a custom
  scenario (#690). `--force-create-upgrade-group`, `--allow-key-override` and `--package-named-key` set the
  `UpgradeConfig`. `upgrade` is no longer listed among the entry points of the `contract` command.
- `Deployer::try_upgrade_with_runtime_args` upgrades a contract with upgrade arguments composed at runtime.
- OdraCLI `upgrade-children` command: `upgrade-children <Factory> --gas <amount> [--<upgrade args>]` upgrades all
  child contracts of a factory from the contracts file with the factory's current code, in one
  `batch_upgrade_child_contract` call with the same upgrade arguments for every child, or one call per
  `--batch-size` children. The children are read from the factory's `ContractDeployed` events.
- `odra::consts` re-exports the names of the `odra_cfg_*` arguments.
- Factory modules (`#[odra::module(factory = on)]`) work on OdraVM: `new_contract`,
  `upgrade_child_contract` and `batch_upgrade_child_contract` deploy and upgrade the children like on
  Casper, only the account that installed the factory may upgrade them, and their events are tracked.
- `odra_modules::dapp` groups the contracts of a dapp: `DappRegistryBase` keeps the dapp metadata and its
  contracts, and `DappContractBase` stores the registry a contract belongs to. A contract belongs to at most one
  dapp: the registry adds a contract only if its `get_dapp_registry` points back to the registry. Neither base
  module checks the caller, so they compose with `Ownable` or `AccessControl` (`DappRegistry` and `DappContract`
  are their external contract traits). `OwnedDappRegistry` is ready to deploy: the owner manages the dapp and a
  contract registered as a registrar may add other contracts. A registrar, e.g. a contract creating contracts
  through a factory, passes `DappContractBase::register_address` to each contract it creates and adds it with
  `DappContractBase::register` (`examples/src/factory/dapp.rs`). The dapp data of a contract lives in one dictionary
  under the `__dapp` named key, every item a whole value (`__dapp->registry`, `__dapp->name`, the
  `__dapp->contracts` and `__dapp->registrars` lists, ...), readable from the chain without calling the contracts;
  a contract composing `DappRegistryBase` calls its `init`. The events keep their fields: an upgrade cannot change
  the schema of an event a contract already emits.
- `odra::named_keys::dictionary_value_storage` keeps a value of a module under a fixed item of a dictionary, so
  several values can share one dictionary and one named key. The storage layout describes the whole
  dictionary, keyed by UTF-8 strings.
- `#[odra(offchain)]` on a `&self` function of a module: the function is not deployed and runs on the
  host against the contract's state, on OdraVM, CasperVM and livenet alike, for reads too expensive or
  too big for an entry point (#594).
- `#[odra::ref_helpers]` on an impl block named after a module or an external contract trait adds its
  functions to both `XxxContractRef` and `XxxHostRef`; `self.contract_address()` works on both
  (`ContractAddress` in the prelude) (#490).
- `#[odra::external_contract]` keeps the annotated trait and implements it for both generated refs, so
  it can be used as a bound; a second, hand-written copy of the trait must go.
- `ContractEnv::call_stack()` and `nth_caller(n)`: every address from the initiating account to the
  contract being executed, on every backend (#501).
- `ContractEnv::debug(message)` prints from a contract on OdraVM and livenet, and on CasperVM when the
  contract is built with the `test-support` feature of `odra` (#616).
- `HostEnv::take_snapshot()` and `restore_snapshot()` bring the test VM back to a saved state (storage,
  balances, events, block time), as often as needed; livenet panics (#533).
- `HostEnv::concurrently(items, |env, item| ..)` runs the closure once per item; on livenet over worker
  threads with their own node connection, 8 at most or `ODRA_MAX_THREADS`, and `concurrently_with` takes
  the limit as an argument (#482).
- Livenet: `gas_report()` and the gas of the last call work (they panicked or returned 0), native events
  are recorded from the execution results of the transactions the environment sends (#538, #511), and
  `get_validator_info` reads the validator's bid.
- Livenet: `ODRA_CASPER_LIVENET_STATE_ROOT_HASH`, and `--state-root-hash` in odra-cli, pin every read to
  a past state of the chain (#572).
- Storage layout: every module implements `odra::schema::SchemaStorageLayout`, `resolve_storage` turns
  a dotted field path into the storage key, `HostEnv::get_storage_value`, `get_named_value` and
  `get_dictionary_value` read raw storage on every backend, `#[odra::module]` takes a `layout`
  argument, and odra-cli has a `storage` command.
- `odra-cli storage <Contract> <path>` works before the contract is deployed too: it still resolves
  the path, the storage key and the type, so `storage` can compute a storage key on its own; it prints
  the value only if the contract is deployed.
- The contract schema has a `storage` section with the storage layout of the contract, and its `types`
  section describes the types that are only stored and never passed to or returned from an entry point.
- odra-cli: `ContractLoaderExt` (`load_from_file`, `load_from_file_named`, `load_from_default_file`)
  loads a contract deployed by the `deploy` command (#566); `Scenario::captures_events()` opts a
  scenario in to event capturing.
- `CasperClient` has an async API: `xxx_async` next to every blocking `xxx` (#544).
- `HostEnv::advance_block_time` and `advance_with_auctions` take a `Duration` as well as milliseconds
  (#589).
- `odra_test::odra_env()` and `casper_env()` pin a test to one backend regardless of `ODRA_BACKEND`.
- Contracts from dependency crates: an `Odra.toml` entry such as `fqn = "odra_modules::erc20::Erc20"`
  builds that crate's wasm and schema from the current project (#617).
- `const fn u512` in the prelude; `cspr!` with a literal is a constant expression.

### Changed
- `cargo odra schema` writes only the contract schema (`resources/casper_contract_schemas`), no longer the
  legacy one (`resources/legacy`) (#689). `bin/build_schema.rs` calls the new `odra_build::contract_schema`;
  `odra_build::schema` still compiles but ignores the legacy schema passed to it.
- `Erc20::mint`, `Erc20::burn` and `Ownable::unchecked_transfer_ownership` are no longer entry points
  of contracts built from `odra-modules` (a deployed `Erc20` let anyone mint); call them from a
  wrapping module that adds its own access control.
- `#[odra::module(name = "..")]` also names the package: the package hash is stored under
  `<name>_package_hash` (#385).
- On livenet a deploy or upgrade whose `init` or `upgrade` reverts returns the contract's error, as on
  the VMs, instead of `ContractDeploymentError("Livenet execution error")`; out of gas is `OutOfGas`.
- The wasm parts of a module are also gated on `odra_module = "<crate>::<Struct>"`, so two crates with
  the same struct name no longer compile into one wasm (#321).
- Livenet makes far fewer RPC calls: global state and dictionary reads are cached per state root hash,
  the state root hash for up to 5 s (dropped after each transaction), and reads rejected with HTTP 429
  are retried with backoff instead of failing.
- The blocking livenet calls share one Tokio runtime and work inside a multi-thread runtime (#544).
  `CasperClient::deploy_wasm` takes `&self`; `get_value`, `get_named_value`, `get_dictionary_value`
  and `events_count` return `Result<Option<_>>`.
- `cargo odra schema`, `build` and `test -b casper` are faster in projects that depend on `odra-cli`,
  which lost its build script (about 4 s less per contract).
- Custom backends and hand-written callers only: `EntryPointsCaller` no longer holds a `HostEnv` and
  `call` takes the `ContractEnv`; `ContractContext` gained `call_stack`, `debug`, `new_child_contract`,
  `upgrade_child_contract` and `caller_holds_factory_access`, `HostContext` gained `take_snapshot`, `restore_snapshot`,
  `thread_env_factory`, `has_contract` and `take_child_contracts`, all with defaults; `EntryPoint` has
  `is_offchain` (use its constructors); `HasEvents` is a supertrait of `OdraContract`; `OdraVm::new()`
  replaces `Default`.
- The livenet examples are scenarios of the examples' `odra_cli` binary (#631, #520); `cargo-odra` is
  `release/0.2.0`.
- `odra-storage-reader` reads the contract's schema file (the `*_schema.json` `odra-build` writes)
  instead of a separate layout file; `StorageReader::from_json`/`new` take its JSON. `odra-cli storage
  <Contract>` (no path) now prints/exports the same `casper_contract_schema_version`, `contract_name`,
  `storage` and `types` fields instead of the removed `StorageLayoutFile`/`STORAGE_LAYOUT_VERSION`.

### Fixed
- The OdraCLI `contract` command calls `new_contract` and `upgrade_child_contract` of a factory with the
  `odra_cfg_*` arguments the factory expects; they failed with `MissingArgument`. `batch_upgrade_child_contract`,
  whose arguments the schema does not describe, is left to the `upgrade-children` command.
- A factory that was never upgraded could not upgrade its children on Casper ("Function not found:
  migrate_events"): its wasm, which the children run, was stripped of the `migrate_events` an upgrade calls. A
  factory keeps the entry point from its installation now.
- OdraVM gave the 10th contract the address of the 1st (and the 11th, 20th, ... those of others): the
  contract number was padded with zeros on the right. It is padded on the left now.
- `#[odra(..)]` mistakes are compile errors at the attribute: unknown, duplicate and malformed
  arguments (they were silently ignored, `#[odra(payable, payable)]` made a function not payable),
  module arguments on an impl block or a trait (only `factory = on` is accepted on an impl), `payable`
  or `non_reentrant` on `init` and `upgrade`, and offchain misuse. Private functions are not entry
  points, so reserved names are allowed on them.
- An entry point argument or a field may use the names the generated code used for its own locals
  (`contract`, `env`, `exec_env`, `result`, `bytes`, ...): the generated locals are `__odra_` prefixed.
  An enum variant field named `result` serialized the wrong value. The hidden module field is
  `__odra_env` (was `__env`); bytes and storage layouts are unchanged.
- An event with a field whose `CLType` is or contains `Any` (an `#[odra::odra_type]`, also inside
  `Option`, `Vec`, a map, `Result` or a tuple) fails at deploy, upgrade and `cargo odra schema` with a
  message naming the field; it deployed, and every emit reverted with a bare `Formatting`.
- No warnings from generated code: `unexpected cfg condition name: odra_module` in a crate without
  `odra_build::build()`, and unused variables in factory modules.
- `XxxHostRef::new(address, env)` registers the contract like `Xxx::load`: on livenet the getters of a
  contract known only by its address (a factory child) failed with `InvalidContractAddress`, on
  CasperVM its offchain functions failed and its events were missing. An address holding no contract
  registers nothing. `load` works on OdraVM and CasperVM; both panicked.
- Native events are counted over all versions of a contract on every backend, so
  `native_events_count`, `get_native_event` and `last_call().native_events()` carry on across an
  upgrade, also of a factory child. `try_upgrade` of a contract the environment never deployed or
  loaded registers it instead of panicking.
- A `HostEnv` never freed its backend (a reference cycle through the `EntryPointsCaller`); dropping it
  now drops the OdraVM or the livenet host.
- OdraVM rolls back contract code and events with the state, like Casper: a reverted `init` or
  `upgrade` (also of a factory child) leaves nothing behind, the events of a reverted call are gone,
  and a restored snapshot brings back the code and the event counts too.
- OdraVM no longer silences panics: its hook is installed once, prints reverts as before and passes
  every other panic on, so `unwrap`, `expect` and failed assertions print again after the first
  OdraVM call.
- Livenet getters and `#[odra(offchain)]` functions: a revert returns the error (`try_*` gets `Err`
  like on the VMs), a nested revert the inner contract's error, another panic `VmError::Panic`;
  `caller()` is the calling account, and the calling contract for a nested getter, as on the VMs; a
  named argument read on the account frame is `None` instead of `todo!`. On CasperVM a getter called
  by an offchain function runs on the host too, with the right caller and call stack.
- Livenet decodes a user error against the schema of the contract that was called (contracts reuse
  small codes, and the first schema with the code used to win), returns `VmError::Other` for an Odra
  error code it does not know instead of panicking, and explains an unfunded sending account instead
  of the node's "no such addressable entity".
- odra-cli `--help`, `--version`, `completions` and `config` work without a livenet configuration; the
  environment is created only for the commands that talk to the network.
- `last_call()` of the first call after `deploy` or `load` no longer includes the events of `init`;
  `CallResult::contract_native_events` returned the CES events.
- `HostEnv::transfer` on CasperVM is a native transfer; it always panicked (#533). CasperVM finds
  `wasm/<Contract>.wasm` in the working directory and its parents, so the one `wasm` directory at a
  workspace root serves every crate.
- Reading a value as the wrong type reverts with the concrete `bytesrepr` error instead of
  `Formatting`; an argument that exists but has the wrong type is `InvalidArg` instead of `MissingArg`
  (#417). No naked `unwrap` or `expect` is left on wasm code paths (#450).
- The gasless CEP-18 example signed its EIP-712 authorization for a domain without the `version`
  field, so every `transfer_with_authorization` on a live network failed; the signing helper is in
  `odra_examples::contracts::gasless_cep18::authorization` (#667).
- `cargo odra generate-client` no longer emits an empty errors enum, which wasm-bindgen rejects (#665).
- `odra-test` no longer declares `#![no_std]`, which broke `no_std` builds of dependents.
- Project templates ignore the `wasm` directory where it is created (the workspace root; `cep18` and
  `cep95` never ignored it).

## [2.9.1] - 2026-08-04
### Fixed
- Full template is now compatible with new Odra
- `#[odra(payable)]` and `#[odra(non_reentrant)]` on `init` or `upgrade` are now a compile error.
  Entrypoints for those functions are generated by a codegen path that never read the flags, so
  the attributes were silently discarded and the contract compiled as if they were never written.

### Added
- Instructions and links for AI agents.

## [2.9.0] - 2026-07-13
### Changed
- In CEP3009, renamed entrypoints's parameter's from `amount` to `value`.

## Fixed
- In CEP18, fixed `transfer_from` to correctly update the `allowance`.

## [2.8.2] - 2026-06-24
### Added
- `ODRA_CASPER_LIVENET_GAS_PRICE_TOLERANCE` environment variable to configure the gas price tolerance for livenet transactions.

### Changed
- Default gas price tolerance for livenet transactions lowered from `5` to `1`.
- Livenet transactions are now logged at debug level before being sent.

## [2.8.1] - 2026-06-11
### Fixed
- Fix security vulnerability in `cep95`.

## [2.8.0] - 2026-06-10
### Changed
- The wasm environment verifies signatures on the host side instead of the contract side, which allows for more efficient signature verification.
- The size of proxy caller reduced by removing unused code and adding optimizations at the compilation level.

## [2.7.2] - 2026-06-03
### Changed
- Fix security vulnerability in `cep-3009` module related to the `nonce` management.

## [2.7.1] - 2026-05-27
### Changed
- Renamed the EIP-712 domain field from `chain_id` to `chain_name` in `CEP-2612`, `CEP-3009`, and the `eip712` helpers for compatibility with `casper-eip-712`.

## [2.7.0] - 2026-05-12
### Added
- `CEP-2612` module in `odra-modules` — a Casper adaptation of EIP-2612 implementing the `permit` flow for CEP-18 tokens.
- `CEP-3009` module in `odra-modules` — a Casper adaptation of EIP-3009 implementing gasless token transfers (`transfer_with_authorization`, `receive_with_authorization`, `cancel_authorization`).
- `eip712` helpers in `odra-modules` (domain separator, struct encoding, hashing) shared by the new CEP-2612 and CEP-3009 modules.
- Named-key based storage for `CEP-2612` and `CEP-3009` (chain id, permit nonces, used authorization nonces).
- `raw_approve` method on `CEP-18` to allow trusted submodules to set allowances on behalf of an owner.
- `GaslessCep18` example contract combining `CEP-18`, `CEP-2612`, and `CEP-3009`, along with a `gassless_payment` livenet example binary.

### Changed
- `cargo-odra` branch bumped to `release/0.1.7`.

## [2.6.0] - 2026-04-03
### Added
- It is possible to use 255 elements in a single module (previously 15).

### Removed
- Host context no longer has RefCell.

### Changed
- `rust-toolchain` updated to `nightly-2026-01-01`.

## [2.5.1] - 2026-03-20
### Fixed
- `casper-client` dependencies are now fixed.

## [2.5.0] - 2026-01-23
### Changed
- Refactor of `CEP-95` token implementation.

### Added
- `set_name`, `set_symbol` and `set_decimals` functions to `CEP-18` module.
- Support for events from RPC to detect transaction success/failure.

## [2.4.0] - 2025-09-02
### Changed
- Refactor of `CEP-95` token implementation.

## [2.3.1] - 2025-08-11
### Added
- `ODRA_CASPER_LIVENET_TTL` environment variable to set the TTL for the Casper livenet.

### Changed
- Transaction TTL changed from 1m to 5m.

## [2.3.0] - 2025-08-11
### Added
- Support for deploying upgradable contracts and possibility to upgrade them.
- Rich stacktrace for OdraVM.

## [2.2.0] - 2025-08-06
### Added
- `DeployerExt::load_or_deploy_with_cfg` in `odra-cli` to make contracts deployment smoother.
- Support for minimum bid amount in OdraVM to reflect the default CasperVM behaviour.
- Contract can query ValidatorInfo for its minimum bid amount.
- Support for deploying upgradable contracts and possibility to upgrade them.

### Fixed
- Fixed mismatch between rewards in OdraVM and CasperVM.
- Improved support for decoding a wider range of types in `odra-cli`.
- Smarter `CasperClient::wait_for_transaction`, that handles empty execution results.

### Changed
- `OdraConfig` trait is now replaced by `InstallConfig` struct.

## [2.1.0] - 2025-07-08
### Added
- `init_dictionary` function in `ContractEnv`.
- `init` functions to all named keys related modules.
- Enforce all named keys in `CEP-18` and `CEP-95` to be initialized in the `init` function.
- New commands in `odra-cli`:
  - `whoami` - prints the address of the current account.
  - `print-events` - prints all events emitted by the contract.
- A base cli implementation in templates.

### Changed
- Signature of functions in `HostEnv`, to accept `&Addressable` instead of `Address`.
- Signature of `emitted_*` functions in `HostEnv`, to accept `T: ToBytes + EventInstance` instead of
a `&T` reference.
- `odra-cli` requires the `gas` parameter to call a mutable entrypoint.
- `__attached_value` is now `attached_value` in `odra-cli`.
- `HostEnv::address() -> &Address` now is `HostEnv::contract_address(&self) -> Address`.
- `Addressable::address()` returns `Address` instead of `&Address`.

## [2.0.1] - 2025-06-06
### Added
- `CEP-95` token implementation in `odra-modules`.
- Psuedorandom number generator in `ContractEnv`.
- Examples of `odra-cli` usage in `odra-examples`.

### Changed
- `CEP-18` is now more relaxed in terms of required entrypoints.

## [2.0.0] - 2025-05-27
### Added
- Support for Casper 2.
- Native Casper events are now supported, alongside CES events:
  - new contract env functions: `emit_native_event`
  - new host env function `emitted_native`, `emitted_native_event`, `native_events` and `native_event_names`
- Support for delegating funds by the contracts: 
  - new contract env functions: `delegate`, `undelegate` and `delegated_amount`
  - new host env functions: `delegated_amount`, `get_validator`, `remove_validator`, `advance_with_auctions`,
  `auction_delay` and `unbonding_delay`
- New contract env function `pseudorandom_bytes` which uses a randomness source from host.
- New host env functions `block_time_millis` and `block_time_secs` to avoid any confusion with EVM based code.
- `odra-bdd` - a new crate for testing Odra contracts using BDD style.
- `odra-cli` - a new crate for creating cli tools for Odra contracts.

### Removed
- Support for Casper 1.

### Changed
- bumped rust-toolchain to `nightly-2024-07-31`

## [1.5.0] - 2025-01-07
### Added
- More public methods in `CEP18` module.

## [1.4.0] - 2024-10-18
### Added
- `deploy_with_cfg` to handle `odra_cfg` args in `livenet`.
- `odra-cli` is now in the repository.

### Fixed
- Calling `init` fails in `odra_vm`.

## [1.3.0] - 2024-08-20
### Added
- `OdraContract` trait grouping module-related structures.
### Changed
- `Deployer` is no longer implemented for `HostRef` but for `OdraContract`.
- `chainspec.toml` file has been updated to be compatible with the latest version
of `casper-execution-engine`.

## [1.2.0] - 2024-07-30
### Added
- `Extern` type for simple external calls.

### Changed
- Allow for reminting tokens in `CEP78`.
- Include custom types into schema.

## [1.1.0] - 2024-06-17
### Added
- Support for CSPR.cloud's auth token.
- `new` method for `Address` to create an address from a string.
- `transfer` function in the `HostEnv` allowing native token transfers between accounts.
- Reverse lookup feature for `CEP78`.
- `Addressable` trait for types that can be converted to `Address`.

### Updated
- Fix `get_block_time` in `casper-rpc-client`.
- Calling `try_` functions in the livenet context now returns a `Result` instead of panicking.
- Improve error messages in the livenet context.
- Update `HostEnv` functions accept `Addressable` instead of `Address`.

## [1.0.0] - 2024-05-23
### Added
- Add `try_deploy` function to the `Deployer` trait, which allows deploying a contract and returning an error if the deployment fails.
- Add `Cep18` to `odra-modules` - a standard for fungible tokens.
- Add `Cep78` to `odra-modules` - a standard for non-fungible tokens.
- Add `cep18` and `cep78` templates.

### Changed
- Update casper crates to the latest versions.
- Fix minor bugs in generated code.
- Fix events collection in submodules.

## [0.9.1] - 2024-04-15
### Changed
- `#[odra::odra_type]` attribute can be applied to all flavors of enums (before applicable to unit-only enums).

## [0.9.0] - 2024-04-02
### Added
- `Maybe<T>` - a type that represents an entrypoint arg that may or may not be present.
- `EntrypointArgument` - a trait for types that can be used as entrypoint arguments.
- an example of using `Maybe<T>` in `odra-examples` crate.
- `get_opt_named_arg_bytes(&str)` in `ContractEnv`
- `odra::contract_def::Argument` has a new `is_required` field.
- `odra-schema` crate for generating contract schema that aligns with Casper Contract Schema.
- `odra::event` proc macro that combines Casper Event Standard and Casper Contract Schema boilerplate code.
- `odra::module` accepts `error` attribute to generate custom error in the schema.
  
### Changed
- update modules and examples to reflect the changes.
- `OdraType` derive macro is now an attribute macro `[odra::odra_type]`.
- `OdraError` derive macro is now an attribute macro `[odra::odra_error]`.

### Fixed
- https://github.com/odradev/odra/issues/391 - compile error when using a type reference in the constructor signature.

## [0.8.1] - 2024-03-01
### Added
- `ContractRef` trait with `new` and `address` functions. All contract references now implement it.
- `disable-allocator` feature for `odra` crate. It allows to disable the allocator used by Odra Framework in
wasm build.
- `odra-build` crate for including the code in contract's build.rs file.

### Changed
- Traits implemented by modules are now also implemented by their `ContractRefs` and `HostRefs`.

## [0.8.0] - 2024-02-06

### Changed
- Replaced `contract_env::` with `self.env()` in the contract context (of type `ContractEnv`).
For example, instead of `contract_env::caller()` use `self.env.caller()`.
- Replaced `test_env` with `odra_test::env()` in the test context (of type `HostEnv`).
- It is no longer possible to put a Mapping inside a Mapping. Use tuple keys instead, for example, instead of
```rust
allowances: Mapping<Address, Mapping<Address, U256>>
```
use
```rust
allowances: Mapping<(Address, Address), U256>
```
- `Ref` has been divided into two: `HostRef` and `ContractRef` depending on the context.
- Storage keys are constructed differently, keep that in mind when querying the storage outside the contract.
- `token_balance(address: Address)` in test context is now `balance_of(address: &Address)`.
- Modules needs to be wrapped in SubModule<> when used in another module.
- `HostRef` (formerly `Ref`) methods parameters accept values even if endpoints expect references.
- `unwrap_or_revert` and `unwrap_or_revert_with` now require `&HostEnv` as a first parameter.
- `Variable` has been renamed to `Var`.
- Spent Gas is taken into account when checking an account balance.
This means that all calls appear to cost 0 gas to the test accounts,
but it is still possible to check the costs of the calls.
- Various changes of method signatures in `odra-modules`, e.g. `&[U256]` changed to `Vec<U256>`
in `on_erc1155_batch_received` method. 
- `get_block_time()` now returns `u64` instead of wrapped type `Blocktime(u64)`.
- The `name` property in `Odra.toml` is not required anymore.
- `odra-casper-backend` crate is now `odra-casper-wasm-env`
- `odra-mock-vm` crate is now `odra-vm`
- `odra-proc-macros` is the only code generation point.

### Removed
- Removed `#[odra::init]` macro - now only one method can be a constructor,
and it has to be named `init`.
- Removed `emit()` method from events. Use `self.env.emit_event(event)` instead.
- Removed `assert_events!` macro. Use `env.emitted_event` and similar methods instead.
- Removed `native_token_metadata()` and its respective structs.
- Removed `assert_exception!` macro. Use `try_` prefix for endpoints instead. It returns a `Result`
which can be used with a regular `assert_eq!` macro.`
- Removed `odra(using)` macro.
- Removed `default()` method from `Deployer`. Use `init()` instead.
- Removed `StaticInstance` and `DynamicInstance` traits. Use `Module` instead.
- Removed `Node` trait.
- Removed `odra-types`, `odra-ir`, `odra-codegen`, `odra-casper-backend`, `odra-casper-shared`, `odra-utils` crates.
- Removed `OdraEvent` trait, `odra` reexports `casper_event_standard` crate instead.

### Added
- `last_call()` in test env with `ContractCallResult` struct which holds all information about the last call.
- `odra::prelude::*` module which reexports all basic types and traits. 
It is recommended to use it in the module code.
- `odra-test` crate providing `HostEnv` for testing purposes.
- `odra-core` crate providing framework core functionalities.
- `odra-casper-rcp-client` crate providing `CasperClient` for interacting with Casper node. 
- `odra-casper-livenet-env` crate providing a host environment fo for the Casper livenet.
- `HostRef` trait - a host side reference to a contract.
- `HostRefLoader` trait for loading a contract from the host environment.
- `EntryPointsCallerProvider` trait.
- `Deployer` trait - a struct implementing that trait can deploy a contract.
- `InitArgs` trait - a struct implementing that trait can be used as a constructor argument.
- `NoArgs` struct, an implementation of `InitArgs` for empty/none (no constructor) arguments.

### Very Brief Upgrade Path
- Copy `bin` folder and `build.rs` files from a freshly generated project
using `cargo-odra` at version at least`0.1.0`.
- Update `Cargo.toml` by removing features and adding [[bin]] sections (See `Cargo.toml` from generated project).
- Update the code to reflect changes in the framework.

## [0.7.0] - 2023-11-07
### Changed
- `no_std` is now the default mode for WASM.
- `odra-types` are the only types crate.

### Removed
- Removed `odra-casper-types` and `odra-mock-vm-types`.
- Removed `OdraType` in favor of `ToBytes` and `FromBytes` traits.

## [0.6.0] - 2023-09-20
### Added
- `std` feature for odra crate.
- `odra::prelude` reexports basic types and traits based on std feature.

### Changed
- Replace `WeeAlloc` with `ink!`'s `BumpAllocator`.

## [0.5.0] - 2023-07-19
### Added
- Signature verification in contract_envs.
- Signature creation in test_envs.
- StaticInstance and DynamicInstance traits.
- Node trait to build static keys at the compilation time.
- `List` now can contain modules.

### Removed
- Crypto module from odra-modules.
- Instance trait.
- derive PartialEq, Eq, Debug from storage building block (Var, Mapping, List).

### Changed
- utilize `KeyMaker` to create storage keys in `casper` and `casper-livenet`.
- Only `payable` entrypoints checks incoming Casper purse and it is optional.
- Casper contract's `cargo_purse` is now created just once and reused.

## [0.4.0] - 2023-06-26
### Added
- `odra-casper-livenet` has new resource: `proxy_caller.wasm`.
- `odra-casper-shared`, `odra-casper-types` and `odra-types` are now `no_std`.
- Modules can have arguments that are references.
- `odra-casper-test-env` has new `gas_report()` function, that shows gas usages.

### Fixed
- Casper gas counting.

### Changed
- `test-env/getter-proxy` is now `proxy-caller`. 
- `proxy_getter.wasm` is now `proxy_caller_with_result.wasm`.
- Casper's `call` methods for wasm build has a new set of arguments including upgradable contracts.
- Support for the Casper 1.5.1 version.

### Removed
- `casper-node` is no longer a dependency for `odra-casper-livenet`.
- `Composer`

## [0.3.1] - 2023-06-01
### Added
- `Composer` - a tool for composing Odra modules' instances.
- Casper's `chainspec.yaml` added to the repository.
- Improvements to numeric conversions.
- `Typed` trait is implemented automatically for `OdraType` types.
- `test_env` exposes `total_gas_used()` function to allow better native token usage tracking.
- `RUST_BACKTRACE=-1` will show the backtrace of the contract calls that panicked.
- Panicked contract calls will print the information about the call.

### Fixed
- Better handling of call stack in MockVM.
- Better handling of native transfers in MockVM.
- Genesis in the MockVM generates more addresses with more tokens.
- Improved `assert_exception!` macro. It no longer needs new instance of Ref.

### Changed
- `transfer_tokens()` now reverts if the transfer failed instead of returning false.
- `advance_block_time_by()` now uses milliseconds instead of seconds.

## [0.3.0] - 2022-05-22
### Added
- new module - `Sequence` - for storing single value in the storage that can be incremented.
- Casper contracts now generate schemas automatically.
containing contract structure and Events schemas following the Casper Event Standard.
- Modules and Mappings now can be a part of a Mapping allowing to nest them.
- Namespaces can be generated manually for a finer control over nesting.
- `#[odra::module(events = [Event1, Event2, ...])]` attribute for modules to generate events.
- `delegate!` macro for delegating calls to other modules.
- `#[odra(non_reeentrant)]` attribute for modules to enable reentrancy guard.
- `#[derive(OdraType)]` for deriving `OdraType` trait for custom types.
- Unit-type Enums can now be OdraTypes.
- New Odra Modules:
  - `Erc721`,
  - `Erc1155`,
  - `Ownable`,
  - `Ownable2Step`,
  - `AccessControl`.
- Experimental `odra-casper-livenet` crate for deploying contracts to Casper Livenet.

### Changed
- `last_call_contract_cost()` is now `last_call_contract_gas_used()`.
- It is no longer possible to build zero address in casper.

### Removed
- `new` method for Address.

## [0.2.0] - 2022-11-23
### Added
- Global `CHANGELOG.md`.
- `odra`
  - `List` collection.
  - Add tests for `Var` and `Mapping`.
  - Contract refs (`*Ref` struct) has `with_tokens()` function to attach tokens to the call.
- `odra-mock-vm`
  - Add `AccountBalance` to store the native token amount associated with the `Address`.
  - Add `CallstackElement` to stack contract execution along with the attached value.
- New crate `odra-mock-vm-types` - encapsulates `mock-vm`-specific types.
- New crate `odra-casper-codegen` - generates Casper contracts, moved from `odra-casper-backend`. 
- New crate `odra-casper-types` - encapsulates `Casper`-specific types.
- `odra-casper-test-env`
  - Add `dummy_contract_env` module.
- New crate `odra-examples`
   - `Ownable` - simple storage, errors, events.
   - `Erc20` - erc-20 standard implementation.
   - `OwnedToken` - modules reuse.
   - `BalanceChecker` - external contract calls.
   - `TimeLockWallet` - payable.
- New crate `odra-modules` a set of reusable modules.
  - `Erc20` - erc-20 token.
  - `WrappedNativeToken` - erc20-based wrapped token.
- `CONTRIBUTING.md` and `SECURITY.md`.
- `justfile`
  
### Changed
- `odra`
    - Features update: rename `wasm` to `casper`, remove `wasm-test`.
    - Features check: setting `casper` and `mock-vm` causes compile error.
    - `Mapping`'s functions: `set()`, `add()`, `subtract()`.
    - `Var`'s functions: `set()`, `add()`, `subtract()`.
    - `Var` and `Mapping` are implemented for `OdraType`.
    - Add `amount` parameter to `call_contract`.
    - `contract_env` and `test_env` are modules not structs.
    - To deploy contract in test, structs no longer have `deploy_*` function, `*Deployer` structs are generated.
    - The default contract constructor is called `*Deployer::default`.
- `odra-types`
  - Add `Type` enum describing all supported types.
  - Rename `Event` to `OdraEvent`.
  - Remove all dependencies.
  - Update `VmError`s.
  - Bring `contract_def` module from `odra` crate.
  - Remove `casper` dependencies from `contract_def`.
- `odra-utils`
  - Remove `odra-types` dependency.
  - Change `event_absolute_position` signature - the function returns `Option<usize>`.
- `odra-codegen`
  - Handle `odra(payable)` attribute.
  - Adjust generated code to framework changes.
- `odra-mock-vm`
  - `MockVM` refactor.
  - `test_env` is a module not a struct.
  - Change `call_contract()` signature.
  - Add `advance_block_time_by()`, `token_balance()`, `one_token()` functions.
- `odra-casper-backend`, `odra-casper-shared`, `odra-casper-test-env` moved from a separate repository.
- `odra-casper-backend`
    - `contract_env` is a module not a struct.
    - Add `one_token()`, `self_balance()`, `attached_value()`, `transfer_tokens()` functions.
    - Change `call_contract()` signature
  - `odra-casper-test-env`
    - `test_env` is a module not a struct.
    - Change `call_contract()` signature.
    - Add `advance_block_time_by()`, `token_balance()`, `one_token()` functions.

### Removed
- `odra` extern bindings.
- `odra-test-env-wrapper` crate.
- Separate changelog files per crate.

## [0.1.0] - 2022-08-10
### Added
- `odra-casper-backend`, `odra-casper-shared`, `odra-casper-test-env` documentation.

## [0.0.1] - 2022-07-20
### Added
- `odra`
  - `contract_def` provides an abstract definition of a smart contract.
  - `external_api` module that defines the api to be implemented by a backed blockchain.
  - `instance` module exposing a trait used to instantiate a module.
  - `variable` and `mapping` modules that allow to read and write single values and collections in smart contracts.
  - `test_utils` module that defines functions and macros to utilize smart contracts testing.
  - `unwrap_or_revert` module that provides a trait for unwrapping values in the context of smart contract.
  - `CHANGELOG.md` and `README.md` files.
- `odra-types`
  - `address` module defines a blockchain-agnostic address struct that can be used for storing contract and account addresses.
  - `arithmetic` module defines traits for safe (revertable), overflowing addition, and subtraction.
  - `event` module that defines an event interface and companion errors.
  - `error` module encapsulates errors that may occur during smart contract execution.
  - `ToBytes` and `FromBytes` traits for structs serialization and deserialization, e.g. events.
  - `CHANGELOG.md` and `README.md` files.
  - Re-export `casper-types` as `odra-types`.
- `odra-utils`
  - `camel_to_snake` function for the contract name conversion.
  - `event_absolute_position` function to calculate the event absolute position.
  - `CHANGELOG.md` and `README.md` files.
- `odra-test-env-wrapper`
  - `TestBackend` defines the api of `libodra_test_env.so`.
  - `on_backend` function to interact with `libodra_test_env.so`.
  - `CHANGELOG.md` and `README.md` files.
- `odra-mock-vm`
  - `TestEnv` and `ContractEnv` implementations used to run tests.
  - `MockVM`, a lightweight blockchain virtual machine.
  - `CHANGELOG.md` and `README.md` files.
- `odra-proc-macros`
  - Procedural macro `odra::module`.
  - Procedural macro `odra::instance`.
  - Procedural macro `odra::external_contract`.
  - Procedural macro `odra::execution_error`.
  - Procedural macro `odra::odra_error`.
  - Derive macro `Event`.
  - `CHANGELOG.md` and `README.md` files.
- `odra-ir`
  - structs responsible for capturing code used to generate code for `odra::module`, `odra::instance`, `odra::external_contract`, `odra::execution_error`, `odra::odra_error`, and `Event` macros.
  - `CHANGELOG.md` and `README.md` files.
- `odra-codegen`
  - code generators for `odra::module`, `odra::instance`, `odra::external_contract`, `odra::execution_error`, `odra::odra_error`, and `Event` macros.
  - `CHANGELOG.md` and `README.md` files.
- `odra-casper-test-env`
  - `getter_proxy` child crate.
  - `CHANGELOG.md` and `README.md` files.
  - `env::CasperTestEnv` that wraps Casper's `InMemoryWasmTestBuilder`.
  - `#[no_mangle]` functions used to communicate with the `libodra_test_env.so`
- `odra-casper-shared`
  - `casper_address::CasperAddress` struct.
  - `CHANGELOG.md` and `README.md` files.
- `odra-casper-backend`
  - `codegen` module that is used to generate wasm file.
  - `backend` module that exports all required `#[no_mangle]` functions and interacts with the Casper Host.
  - `CHANGELOG.md` and `README.md` files.
- `odra-casper-getter-proxy`
  - `getter_proxy.rs` binary file.
