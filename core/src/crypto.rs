//! Cryptographic utilities.

use crate::prelude::*;
use casper_types::account::AccountHash;
use casper_types::{PublicKey, SecretKey};

/// Generates a key pair map of the given size.
/// The key pairs are generated deterministically from the index.
///
/// # Arguments
///
/// * `size` - The number of key pairs to generate.
///
/// # Returns
///
/// A map containing the generated key pairs.
pub fn generate_key_pairs(amount: u8) -> BTreeMap<Address, (SecretKey, PublicKey)> {
    let mut accounts = BTreeMap::new();
    for i in 0..amount {
        // Create keypair.
        let secret_key = SecretKey::ed25519_from_bytes([i; 32]).unwrap_or_else(|_| {
            panic!(
                "Couldn't construct a secret key from {}. This shouldn't happen!",
                i
            )
        });
        let public_key = PublicKey::from(&secret_key);

        // Create an AccountHash from a public key.
        let account_addr = AccountHash::from(&public_key);

        // Create a GenesisAccount.
        accounts.insert(account_addr.into(), (secret_key, public_key));
    }
    accounts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys are ed25519 keys made of the repeated bytes 0, 1, ...: the test accounts of
    /// every host backend depend on them.
    #[test]
    fn key_pairs_come_from_repeated_bytes() {
        let accounts = generate_key_pairs(2);

        assert_eq!(accounts.len(), 2);
        for i in 0..2u8 {
            let public_key = PublicKey::from(&SecretKey::ed25519_from_bytes([i; 32]).unwrap());
            let address: Address = AccountHash::from(&public_key).into();
            assert_eq!(accounts.get(&address).unwrap().1, public_key);
        }
    }
}
