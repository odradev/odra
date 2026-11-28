#![doc = "Odra's library of plug and play modules"]
#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), no_main)]

extern crate alloc;

pub mod access;
pub mod cep18;
pub mod cep18_token;
#[cfg(feature = "eip712")]
pub mod cep2612;
#[cfg(feature = "eip712")]
pub mod cep3009;
pub mod cep95;
pub mod cep96;
pub mod dapp;
#[cfg(feature = "eip712")]
mod eip712;
pub mod erc1155;
pub mod erc1155_receiver;
pub mod erc1155_token;
pub mod erc20;
pub mod erc721;
pub mod erc721_receiver;
pub mod erc721_token;
pub mod security;
pub mod wrapped_native;

#[cfg(test)]
pub(crate) mod test_utils {
    use odra::casper_types::bytesrepr::{FromBytes, ToBytes};
    use odra::host::HostEnv;
    use odra::prelude::*;
    use odra::schema::{resolve_storage, StorageKind, StorageLocation};

    /// The value under the named key `name` of `contract`.
    pub fn named_value<T: FromBytes, R: Addressable>(
        env: &HostEnv,
        contract: &R,
        name: &str
    ) -> Option<T> {
        env.get_named_value(&contract.address(), name)
            .map(|bytes| T::from_bytes(&bytes).expect("value parses").0)
    }

    /// The value under `key` in the dictionary named `dictionary` of `contract`.
    pub fn dictionary_value<T: FromBytes, R: Addressable>(
        env: &HostEnv,
        contract: &R,
        dictionary: &str,
        key: &str
    ) -> Option<T> {
        env.get_dictionary_value(&contract.address(), dictionary, key.as_bytes())
            .map(|bytes| T::from_bytes(&bytes).expect("value parses").0)
    }

    /// The dictionary key of a `base64_encoded_key_value_storage`: the key's bytes, base64-encoded.
    pub fn base64_key<K: ToBytes>(key: &K) -> String {
        use base64::prelude::{Engine, BASE64_STANDARD};
        BASE64_STANDARD.encode(key.to_bytes().expect("key serializes"))
    }

    /// The dictionary key the storage layout gives for `keys` under the field `path`. The tests
    /// take only the key from it, and write the dictionary name out.
    pub fn layout_key(layout: &StorageKind, path: &str, keys: &[Vec<u8>]) -> String {
        let query = resolve_storage(layout, path, keys).expect("path resolves");
        let StorageLocation::Dictionary { key, .. } = query.location else {
            panic!("{path} is not in a dictionary")
        };
        key
    }

    /// Whether the last event of `contract` is `event`. It compares the bytes, so unlike
    /// `HostEnv::get_event` it also tells apart two events of the same shape, such as `Burn`
    /// and `Withdrawal`: `get_event` does not check the event name.
    pub fn last_event_is<T: ToBytes, R: Addressable>(
        env: &HostEnv,
        contract: &R,
        event: T
    ) -> bool {
        let count = env.events_count(contract);
        count > 0
            && env.get_event_bytes(contract, count - 1).ok()
                == Some(event.to_bytes().expect("event serializes").into())
    }
}
