//! Client for interacting with Casper node.

use crate::casper_client::{
    configuration::CasperClientConfiguration, transaction_watcher::TransactionWatcher
};
use crate::error::LivenetError;
use crate::log;
use casper_types::bytesrepr::Bytes;
use casper_types::contract_messages::{MessagePayload, Messages};
use casper_types::{Digest, EntityAddr, Key, StoredValue, U512};
use odra_core::{DeployReport, GasReport};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub mod accounts;
pub mod configuration;
mod node;
mod queries;
pub mod transaction_watcher;
mod transactions;
mod validators;

/// Environment variable holding a path to a secret key of a main account.
pub const ENV_SECRET_KEY: &str = "ODRA_CASPER_LIVENET_SECRET_KEY_PATH";
/// Environment variable holding an address of the casper node exposing RPC API.
pub const ENV_NODE_ADDRESS: &str = "ODRA_CASPER_LIVENET_NODE_ADDRESS";
/// Environment variable holding the URL of the events stream.
pub const ENV_EVENTS_ADDRESS: &str = "ODRA_CASPER_LIVENET_EVENTS_URL";
/// Environment variable holding a name of the chain.
pub const ENV_CHAIN_NAME: &str = "ODRA_CASPER_LIVENET_CHAIN_NAME";
/// Environment variable holding a filename prefix for additional accounts.
pub const ENV_ACCOUNT_PREFIX: &str = "ODRA_CASPER_LIVENET_KEY_";
/// Environment variable holding cspr.cloud auth token.
pub const ENV_CSPR_CLOUD_AUTH_TOKEN: &str = "CSPR_CLOUD_AUTH_TOKEN";
/// Environment variable holding a path to an additional .env file.
pub const ENV_LIVENET_ENV_FILE: &str = "ODRA_CASPER_LIVENET_ENV";
/// Environment variable holding TTL for transactions.
pub const ENV_TTL: &str = "ODRA_CASPER_LIVENET_TTL";
/// Environment variable holding gas price tolerance for transactions.
pub const ENV_GAS_PRICE_TOLERANCE: &str = "ODRA_CASPER_LIVENET_GAS_PRICE_TOLERANCE";
/// Environment variable pinning every read to a past state root hash (hex). Transactions are
/// refused while it is set.
pub const ENV_STATE_ROOT_HASH: &str = "ODRA_CASPER_LIVENET_STATE_ROOT_HASH";

pub type Result<T> = core::result::Result<T, LivenetError>;

const TRANSACTION_WAIT_TIME: u64 = 10;
const TRANSACTION_MAX_RETRIES: u64 = 12;
/// How long a fetched state root hash is reused for queries. Every transaction sent by this
/// client drops it earlier, so the client's own writes are always visible to its next read.
const STATE_ROOT_HASH_TTL: Duration = Duration::from_secs(5);

/// Client for interacting with Casper node.
///
/// Every network call comes in two flavours:
/// - `xxx_async`: an `async fn`, the actual implementation. Use it from async code; several of them
///   can run at once with `futures::future::join_all` or `tokio::join!` (the futures borrow the
///   client, so they run on one task, which is all the concurrency the network needs).
/// - `xxx`: a blocking wrapper that drives the async one with [`utils::block_on`](crate::utils::block_on)
///   on a process-wide Tokio runtime. This is what the livenet `HostEnv` uses. It also works inside
///   a multi-thread Tokio runtime; inside a current-thread runtime it panics, use the async flavour.
///
/// The client keeps no runtime of its own, so it can be created and used from any thread; the
/// livenet `HostEnv` builds one per thread when work runs concurrently.
pub struct CasperClient {
    pub configuration: CasperClientConfiguration,
    watcher: TransactionWatcher,
    active_account: usize,
    gas: U512,
    /// A state root hash every read is pinned to (`ODRA_CASPER_LIVENET_STATE_ROOT_HASH`).
    pinned_state_root_hash: Option<Digest>,
    /// Cached state root hash and the time it was fetched, see [STATE_ROOT_HASH_TTL].
    state_root_hash: RefCell<Option<(Digest, Instant)>>,
    /// Query responses, valid for one state root hash.
    query_cache: RefCell<QueryCache>,
    /// The messages (native events) emitted by the transactions this client sent, per emitting
    /// entity, in emission order. A message is only reported in the execution result of its
    /// transaction, so this is the only place they can be read from later.
    native_events: RefCell<BTreeMap<EntityAddr, Vec<Bytes>>>,
    /// The gas consumed by the wasm deploys and contract calls this client sent, failed ones
    /// included, in sending order.
    gas_report: RefCell<GasReport>,
    /// The gas consumed by the last transaction this client sent, a transfer included.
    last_transaction_gas: RefCell<U512>
}

/// Responses of global state and dictionary queries, keyed by the state root hash they were
/// read at. A query at a fixed state root is deterministic, so serving it from here is the same
/// as asking the node again; the whole map is dropped whenever the state root hash the queries
/// use moves on (see [STATE_ROOT_HASH_TTL]).
#[derive(Default)]
struct QueryCache {
    state_root_hash: Option<Digest>,
    global_state: BTreeMap<(Key, Vec<String>), Option<StoredValue>>,
    dictionary: BTreeMap<(String, String, String), Option<Bytes>>
}

impl QueryCache {
    /// Drops everything read at another state root.
    fn reset_to(&mut self, state_root_hash: Digest) {
        if self.state_root_hash != Some(state_root_hash) {
            self.state_root_hash = Some(state_root_hash);
            self.global_state.clear();
            self.dictionary.clear();
        }
    }
}

impl CasperClient {
    /// Creates new CasperClient.
    pub fn new(configuration: CasperClientConfiguration) -> Self {
        let timeout = Duration::from_secs(TRANSACTION_WAIT_TIME * TRANSACTION_MAX_RETRIES);
        let watcher = TransactionWatcher::new(&configuration, timeout);
        if let Some(digest) = configuration.state_root_hash {
            log::info(format!(
                "Reads pinned to state root hash {}; transactions are disabled.",
                base16::encode_lower(&digest)
            ));
        }
        CasperClient {
            pinned_state_root_hash: configuration.state_root_hash,
            configuration,
            watcher,
            active_account: 0,
            gas: U512::zero(),
            state_root_hash: RefCell::new(None),
            query_cache: RefCell::new(QueryCache::default()),
            native_events: RefCell::new(BTreeMap::new()),
            gas_report: RefCell::new(GasReport::new()),
            last_transaction_gas: RefCell::new(U512::zero())
        }
    }

    /// Remembers the messages of a transaction this client sent, see [Self::native_events].
    pub(crate) fn record_messages(&self, messages: Messages) {
        let mut native_events = self.native_events.borrow_mut();
        for message in messages {
            if let MessagePayload::Bytes(bytes) = message.payload() {
                native_events
                    .entry(*message.entity_addr())
                    .or_default()
                    .push(bytes.clone());
            }
        }
    }

    /// Remembers the gas consumed by a transaction this client sent; `report` is its entry in
    /// [Self::gas_report], a transfer has none.
    pub(crate) fn record_gas(&self, gas: U512, report: Option<DeployReport>) {
        *self.last_transaction_gas.borrow_mut() = gas;
        if let Some(report) = report {
            self.gas_report.borrow_mut().push(report);
        }
    }

    /// The gas consumed by every wasm deploy and contract call sent by this client, failed ones
    /// included. Transfers are left out, as on CasperVM.
    pub fn gas_report(&self) -> GasReport {
        self.gas_report.borrow().clone()
    }

    /// The gas consumed by the last transaction sent by this client (zero before the first one).
    pub fn last_transaction_gas(&self) -> U512 {
        *self.last_transaction_gas.borrow()
    }

    /// The number of native events recorded for the entities `entity_addrs` together, see
    /// [Self::native_events].
    pub(crate) fn recorded_native_events_count(&self, entity_addrs: &[EntityAddr]) -> usize {
        let native_events = self.native_events.borrow();
        entity_addrs
            .iter()
            .map(|entity_addr| native_events.get(entity_addr).map_or(0, Vec::len))
            .sum()
    }

    /// The `index`-th native event recorded for the entities `entity_addrs`, counted over them in
    /// order, see [Self::native_events].
    pub(crate) fn recorded_native_event(
        &self,
        entity_addrs: &[EntityAddr],
        index: usize
    ) -> Option<Bytes> {
        let native_events = self.native_events.borrow();
        entity_addrs
            .iter()
            .flat_map(|entity_addr| native_events.get(entity_addr).into_iter().flatten())
            .nth(index)
            .cloned()
    }

    /// Global state query response cached at `state_root_hash`, if any.
    pub(crate) fn cached_global_state(
        &self,
        state_root_hash: Digest,
        key: &Key,
        path: &[String]
    ) -> Option<Option<StoredValue>> {
        let mut cache = self.query_cache.borrow_mut();
        cache.reset_to(state_root_hash);
        cache.global_state.get(&(*key, path.to_vec())).cloned()
    }

    pub(crate) fn cache_global_state(
        &self,
        state_root_hash: Digest,
        key: Key,
        path: Vec<String>,
        value: Option<StoredValue>
    ) {
        let mut cache = self.query_cache.borrow_mut();
        cache.reset_to(state_root_hash);
        cache.global_state.insert((key, path), value);
    }

    /// Dictionary item response cached at `state_root_hash`, if any.
    pub(crate) fn cached_dictionary_item(
        &self,
        state_root_hash: Digest,
        item: &(String, String, String)
    ) -> Option<Option<Bytes>> {
        let mut cache = self.query_cache.borrow_mut();
        cache.reset_to(state_root_hash);
        cache.dictionary.get(item).cloned()
    }

    pub(crate) fn cache_dictionary_item(
        &self,
        state_root_hash: Digest,
        item: (String, String, String),
        value: Option<Bytes>
    ) {
        let mut cache = self.query_cache.borrow_mut();
        cache.reset_to(state_root_hash);
        cache.dictionary.insert(item, value);
    }

    /// The state root hash all reads are pinned to, if any.
    pub fn pinned_state_root_hash(&self) -> Option<Digest> {
        self.pinned_state_root_hash
    }

    /// Fails when reads are pinned to a past state root hash: a transaction would execute at the
    /// chain tip and its effects would never show up in the pinned view.
    fn ensure_not_pinned(&self) -> Result<()> {
        match self.pinned_state_root_hash {
            None => Ok(()),
            Some(digest) => Err(LivenetError::ClientError(format!(
                "Transactions are disabled while reads are pinned to state root hash {} \
                 ({ENV_STATE_ROOT_HASH})",
                base16::encode_lower(&digest)
            )))
        }
    }

    /// Returns the pinned state root hash, or the cached one if it is younger than
    /// [STATE_ROOT_HASH_TTL].
    fn cached_state_root_hash(&self) -> Option<Digest> {
        if self.pinned_state_root_hash.is_some() {
            return self.pinned_state_root_hash;
        }
        self.state_root_hash
            .borrow()
            .filter(|(_, fetched_at)| fetched_at.elapsed() < STATE_ROOT_HASH_TTL)
            .map(|(digest, _)| digest)
    }

    fn cache_state_root_hash(&self, digest: Digest) {
        *self.state_root_hash.borrow_mut() = Some((digest, Instant::now()));
    }

    /// Forgets the cached state root hash; called after every transaction this client sends.
    /// A pinned state root hash stays.
    pub fn invalidate_state_root_hash(&self) {
        *self.state_root_hash.borrow_mut() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::casper_client::configuration::CasperClientConfiguration;

    fn configuration(state_root_hash: Option<Digest>) -> CasperClientConfiguration {
        CasperClientConfiguration {
            node_address: "http://localhost:11101".to_string(),
            events_url: "http://localhost:18101/events".to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash
        }
    }

    #[test]
    fn pinned_state_root_hash_is_used_and_survives_invalidation() {
        let digest = Digest::hash(b"past");
        let client = CasperClient::new(configuration(Some(digest)));
        assert_eq!(client.cached_state_root_hash(), Some(digest));
        client.invalidate_state_root_hash();
        assert_eq!(client.cached_state_root_hash(), Some(digest));
        assert!(client.ensure_not_pinned().is_err());
    }

    #[test]
    fn unpinned_client_starts_without_a_cached_hash() {
        let client = CasperClient::new(configuration(None));
        assert_eq!(client.cached_state_root_hash(), None);
        assert!(client.ensure_not_pinned().is_ok());
        client.cache_state_root_hash(Digest::hash(b"now"));
        assert!(client.cached_state_root_hash().is_some());
        client.invalidate_state_root_hash();
        assert_eq!(client.cached_state_root_hash(), None);
    }

    fn digest(seed: u8) -> Digest {
        Digest::hash([seed])
    }

    fn cl_value(value: u32) -> StoredValue {
        StoredValue::CLValue(casper_types::CLValue::from_t(value).unwrap())
    }

    #[test]
    fn query_cache_is_dropped_when_the_state_root_hash_moves_on() {
        let client = CasperClient::new(configuration(None));
        let key = Key::Hash([1; 32]);
        let item = ("hash-01".to_string(), "state".to_string(), "k".to_string());
        let bytes = Bytes::from(vec![7u8]);
        client.cache_global_state(digest(1), key, vec![], Some(cl_value(1)));
        client.cache_dictionary_item(digest(1), item.clone(), Some(bytes.clone()));
        assert_eq!(
            client.cached_global_state(digest(1), &key, &[]),
            Some(Some(cl_value(1)))
        );
        assert_eq!(
            client.cached_dictionary_item(digest(1), &item),
            Some(Some(bytes))
        );
        assert_eq!(client.cached_dictionary_item(digest(2), &item), None);
        assert_eq!(client.cached_global_state(digest(2), &key, &[]), None);
    }

    #[test]
    fn caching_at_a_new_state_root_hash_starts_a_new_cache() {
        let client = CasperClient::new(configuration(None));
        let key = Key::Hash([1; 32]);
        let item = ("hash-01".to_string(), "state".to_string(), "k".to_string());
        client.cache_dictionary_item(digest(1), item.clone(), Some(Bytes::from(vec![1u8])));
        client.cache_global_state(digest(2), key, vec![], Some(cl_value(2)));
        assert_eq!(
            client.cached_global_state(digest(2), &key, &[]),
            Some(Some(cl_value(2)))
        );
        assert_eq!(client.cached_dictionary_item(digest(2), &item), None);
        client.cache_dictionary_item(digest(3), item.clone(), None);
        assert_eq!(client.cached_dictionary_item(digest(3), &item), Some(None));
        assert_eq!(client.cached_global_state(digest(3), &key, &[]), None);
    }

    #[test]
    fn global_state_is_cached_per_path() {
        let client = CasperClient::new(configuration(None));
        let key = Key::Hash([1; 32]);
        let path = vec!["counter".to_string()];
        client.cache_global_state(digest(1), key, path.clone(), Some(cl_value(5)));
        assert_eq!(client.cached_global_state(digest(1), &key, &[]), None);
        assert_eq!(
            client.cached_global_state(digest(1), &key, &path),
            Some(Some(cl_value(5)))
        );
    }

    fn message(
        entity: EntityAddr,
        payload: MessagePayload
    ) -> casper_types::contract_messages::Message {
        casper_types::contract_messages::Message::new(
            entity,
            payload,
            "odra_events".to_string(),
            casper_types::contract_messages::TopicNameHash::new([0x4d; 32]),
            0,
            0
        )
    }

    #[test]
    fn native_events_are_counted_and_read_over_every_entity_in_order() {
        let client = CasperClient::new(configuration(None));
        let old = EntityAddr::SmartContract([1; 32]);
        let new = EntityAddr::SmartContract([2; 32]);
        let bytes = |b: u8| Bytes::from(vec![b]);
        client.record_messages(vec![
            message(new, MessagePayload::Bytes(bytes(3))),
            message(old, MessagePayload::Bytes(bytes(1))),
            message(old, MessagePayload::String("not an event".to_string())),
            message(old, MessagePayload::Bytes(bytes(2))),
        ]);
        let versions = [old, new];
        assert_eq!(client.recorded_native_events_count(&versions), 3);
        assert_eq!(client.recorded_native_events_count(&[new]), 1);
        assert_eq!(client.recorded_native_event(&versions, 0), Some(bytes(1)));
        assert_eq!(client.recorded_native_event(&versions, 1), Some(bytes(2)));
        assert_eq!(client.recorded_native_event(&versions, 2), Some(bytes(3)));
        assert_eq!(client.recorded_native_event(&versions, 3), None);
        assert_eq!(
            client.recorded_native_events_count(&[EntityAddr::SmartContract([9; 32])]),
            0
        );
    }

    #[test]
    fn last_transaction_gas_is_the_latest_recorded() {
        let client = CasperClient::new(configuration(None));
        assert_eq!(client.last_transaction_gas(), U512::zero());
        client.record_gas(U512::from(42), None);
        assert_eq!(client.last_transaction_gas(), U512::from(42));
        assert_eq!(client.gas_report().iter().count(), 0);
    }

    #[test]
    fn cached_state_root_hash_expires() {
        let client = CasperClient::new(configuration(None));
        let fetched = |age: u64| {
            Instant::now()
                .checked_sub(Duration::from_secs(age))
                .unwrap()
        };
        *client.state_root_hash.borrow_mut() = Some((digest(1), fetched(4)));
        assert_eq!(client.cached_state_root_hash(), Some(digest(1)));
        *client.state_root_hash.borrow_mut() = Some((digest(1), fetched(6)));
        assert_eq!(client.cached_state_root_hash(), None);
    }

    #[test]
    fn pinned_state_root_hash_is_reported_and_named_in_the_refusal() {
        let pinned = Digest::hash(b"past");
        let client = CasperClient::new(configuration(Some(pinned)));
        assert_eq!(client.pinned_state_root_hash(), Some(pinned));
        match client.ensure_not_pinned() {
            Err(LivenetError::ClientError(message)) => {
                assert!(
                    message.contains(&base16::encode_lower(&pinned)),
                    "{message}"
                );
                assert!(message.contains(ENV_STATE_ROOT_HASH), "{message}");
            }
            other => panic!("unexpected {other:?}")
        }
        assert_eq!(
            CasperClient::new(configuration(None)).pinned_state_root_hash(),
            None
        );
    }
}
