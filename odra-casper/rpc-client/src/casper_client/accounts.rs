//! Account management methods.

use crate::casper_client::Result;
use crate::error::LivenetError;
use casper_client::JsonRpcId;
use casper_types::bytesrepr::{Bytes, ToBytes};
use casper_types::{PublicKey, SecretKey, U512};
use itertools::Itertools;
use odra_core::casper_types::crypto::sign;
use odra_core::prelude::*;
use rand::random;

/// Account management methods implementation for CasperClient.
impl super::CasperClient {
    /// Sets the amount of gas for the next deployment.
    pub fn set_gas(&mut self, gas: u64) {
        self.gas = gas.into();
    }

    /// The amount of gas attached to the next transaction.
    pub fn gas(&self) -> U512 {
        self.gas
    }

    /// Public key of the client account.
    pub fn public_key(&self) -> PublicKey {
        PublicKey::from(&self.configuration.secret_keys[self.active_account])
    }

    /// Public key of the account address.
    pub fn address_public_key(&self, address: &Address) -> PublicKey {
        PublicKey::from(self.address_secret_key(address))
    }

    /// Secret key of the client account.
    pub fn secret_key(&self) -> &SecretKey {
        &self.configuration.secret_keys[self.active_account]
    }

    /// Signs the message using keys associated with an address.
    pub fn sign_message(&self, message: &Bytes, address: &Address) -> Result<Bytes> {
        let secret_key = self.address_secret_key(address);
        let public_key = &PublicKey::from(secret_key);
        let signature = sign(message, secret_key, public_key)
            .to_bytes()
            .map_err(|_| LivenetError::SerializationError)?;
        Ok(Bytes::from(signature))
    }

    /// Address of the client account.
    pub fn caller(&self) -> Address {
        Address::from(self.public_key())
    }

    /// Address of the account loaded to the client.
    pub fn get_account(&self, index: usize) -> Address {
        if index >= self.secret_keys().len() {
            panic!("Key for account with index {} is not loaded", index);
        }
        Address::from(PublicKey::from(&self.secret_keys()[index]))
    }

    /// Sets the caller account.
    pub fn set_caller(&mut self, address: Address) {
        match self
            .secret_keys()
            .iter()
            .find_position(|key| Address::from(PublicKey::from(*key)) == address)
        {
            Some((index, _)) => {
                self.active_account = index;
            }
            None => panic!("Key for address {:?} is not loaded", address)
        }
    }

    fn address_secret_key(&self, address: &Address) -> &SecretKey {
        match self
            .secret_keys()
            .iter()
            .find(|key| Address::from(PublicKey::from(*key)) == *address)
        {
            Some(secret_key) => secret_key,
            None => panic!("Key for address {:?} is not loaded", address)
        }
    }

    fn secret_keys(&self) -> &Vec<SecretKey> {
        &self.configuration.secret_keys
    }

    pub(crate) fn rpc_id(&self) -> String {
        let random_number: u32 = random();
        random_number.to_string()
    }

    pub(crate) fn rpc_id_typed(&self) -> JsonRpcId {
        JsonRpcId::String("1".to_string())
    }
}

#[cfg(test)]
mod tests {
    use crate::casper_client::configuration::CasperClientConfiguration;
    use crate::casper_client::CasperClient;
    use casper_types::bytesrepr::{Bytes, FromBytes};
    use casper_types::{crypto, PublicKey, SecretKey, Signature, U512};
    use odra_core::prelude::*;

    /// A test key generated from a fixed seed.
    fn key(seed: u8) -> SecretKey {
        SecretKey::ed25519_from_bytes([seed; 32]).unwrap()
    }

    fn public_key(seed: u8) -> PublicKey {
        PublicKey::from(&key(seed))
    }

    fn client() -> CasperClient {
        CasperClient::new(CasperClientConfiguration {
            node_address: "http://localhost:1".to_string(),
            events_url: "http://localhost:1/events".to_string(),
            chain_name: "casper-net-1".to_string(),
            secret_keys: vec![key(1), key(2)],
            secret_key_paths: vec![],
            cspr_cloud_auth_token: None,
            gas_price_tolerance: 1,
            ttl: 300,
            state_root_hash: None
        })
    }

    #[test]
    fn gas_is_what_was_set() {
        let mut client = client();
        assert_eq!(client.gas(), U512::zero());
        client.set_gas(7);
        assert_eq!(client.gas(), U512::from(7));
    }

    #[test]
    fn the_first_account_is_the_caller_until_another_is_selected() {
        let mut client = client();
        assert_eq!(client.caller(), Address::from(public_key(1)));
        assert_eq!(client.get_account(0), Address::from(public_key(1)));
        assert_eq!(client.get_account(1), Address::from(public_key(2)));
        client.set_caller(client.get_account(1));
        assert_eq!(client.caller(), Address::from(public_key(2)));
        assert_eq!(client.public_key(), public_key(2));
        assert_eq!(PublicKey::from(client.secret_key()), public_key(2));
    }

    #[test]
    #[should_panic(expected = "Key for account with index 2 is not loaded")]
    fn account_past_the_loaded_keys_panics() {
        client().get_account(2);
    }

    #[test]
    #[should_panic(expected = "is not loaded")]
    fn selecting_an_account_without_a_key_panics() {
        let mut client = client();
        client.set_caller(Address::from(public_key(3)));
    }

    #[test]
    fn messages_are_signed_with_the_key_of_the_given_address() {
        let client = client();
        let second = client.get_account(1);
        assert_eq!(client.address_public_key(&second), public_key(2));
        let message = Bytes::from(b"hello".to_vec());
        let signature = client.sign_message(&message, &second).unwrap();
        let (signature, rest) = Signature::from_bytes(&signature).unwrap();
        assert!(rest.is_empty());
        assert!(crypto::verify(&message, &signature, &public_key(2)).is_ok());
        assert!(crypto::verify(&message, &signature, &public_key(1)).is_err());
    }
}
