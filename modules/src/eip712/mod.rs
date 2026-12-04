mod domain;
mod encode;
mod hash;

pub(crate) use domain::domain_separator;
pub(crate) use encode::*;
pub(crate) use hash::hash_typed_data;

#[cfg(test)]
mod tests {
    //! Known answers computed from the EIP-712 rules, not with the helpers under test, so a change to
    //! a helper does not pass unnoticed by a test that signs with the same helper.
    use super::*;
    use casper_eip_712::keccak256;
    use odra::casper_types::{account::AccountHash, contracts::ContractPackageHash};
    use odra::prelude::*;

    const HASH: [u8; 32] = [7u8; 32];

    #[test]
    fn domain_separator_hashes_name_version_chain_and_contract() {
        let contract = Address::Contract(ContractPackageHash::new(HASH));
        let domain = domain_separator("Token", "1", "casper-test".to_string(), contract);

        let type_hash = keccak256(
            b"EIP712Domain(string name,string version,string chain_name,bytes32 contract_package_hash)"
        );
        let mut encoded = Vec::new();
        encoded.extend(type_hash);
        encoded.extend(keccak256(b"Token"));
        encoded.extend(keccak256(b"1"));
        encoded.extend(keccak256(b"casper-test"));
        encoded.extend(HASH);
        assert_eq!(domain.separator_hash(), keccak256(&encoded));
    }

    #[test]
    fn hash_typed_data_follows_eip_191_version_1() {
        let contract = Address::Contract(ContractPackageHash::new(HASH));
        let domain = domain_separator("Token", "1", "casper-test".to_string(), contract);
        let typehash = [3u8; 32];
        let data = vec![5u8; 64];

        let mut struct_data = typehash.to_vec();
        struct_data.extend(&data);
        let mut message = vec![0x19, 0x01];
        message.extend(domain.separator_hash());
        message.extend(keccak256(&struct_data));

        assert_eq!(hash_typed_data(domain, typehash, data), keccak256(&message));
    }

    #[test]
    fn an_address_is_hashed_with_its_key_tag() {
        let mut account = vec![0u8];
        account.extend(HASH);
        let mut contract = vec![1u8];
        contract.extend(HASH);

        assert_eq!(
            encode_address(Address::Account(AccountHash::new(HASH))),
            keccak256(&account)
        );
        assert_eq!(
            encode_address(Address::Contract(ContractPackageHash::new(HASH))),
            keccak256(&contract)
        );
    }
}
