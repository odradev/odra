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
    use odra::casper_types::bytesrepr::ToBytes;
    use odra::host::HostEnv;
    use odra::prelude::Addressable;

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
