//! Better address representation for Casper.
use crate::prelude::*;
use crate::{AddressError, VmError};
use casper_types::contracts::ContractPackageHash;
use casper_types::system::Caller;
use casper_types::{
    account::AccountHash,
    bytesrepr::{self, FromBytes, ToBytes},
    CLType, CLTyped, EntityAddr, HashAddr, Key, PackageHash, PublicKey
};
use serde::{Deserialize, Serialize};

/// The length of the hash part of an address.
const ADDRESS_HASH_LENGTH: usize = 64;

/// The kind of [`Address`] a string prefix stands for.
#[derive(Clone, Copy)]
enum AddressKind {
    Account,
    Contract
}

/// The forms an [`Address`] writes itself in, and so the only ones [`Address::from_str`] reads:
/// `account-hash-` and `hash-` from [`ToString`] (the [`Key`] form, also used by serde), and
/// `entity-account-` and `contract-package-` from [`Address::to_formatted_string`].
const GENERATED_FORMATS: [(&[u8], AddressKind); 4] = [
    (b"account-hash-", AddressKind::Account),
    (b"entity-account-", AddressKind::Account),
    (b"hash-", AddressKind::Contract),
    (b"contract-package-", AddressKind::Contract)
];

/// Other forms of a contract package hash that [`Address::new`] reads too: `package-` (Casper 2.0
/// [`PackageHash`]) and `contract-package-wasm` (casper-types 1.x [`ContractPackageHash`]).
const OTHER_FORMATS: [(&[u8], AddressKind); 2] = [
    (b"package-", AddressKind::Contract),
    (b"contract-package-wasm", AddressKind::Contract)
];

/// An enum representing an [`AccountHash`] or a [`ContractPackageHash`].
///
/// # String forms
///
/// As a string, an address is a prefix followed by its 32-byte hash as 64 hex digits (lower or
/// upper case). The prefix says which variant it is:
///
/// | prefix | variant | written by | [`Address::from_str`], serde | [`Address::new`] |
/// | --- | --- | --- | --- | --- |
/// | `account-hash-` | `Account` | [`ToString`], serde ([`Key::Account`]) | yes | yes |
/// | `entity-account-` | `Account` | [`Address::to_formatted_string`] | yes | yes |
/// | `hash-` | `Contract` | [`ToString`], serde ([`Key::Hash`]) | yes | yes |
/// | `contract-package-` | `Contract` | [`Address::to_formatted_string`] | yes | yes |
/// | `package-` | `Contract` | - (Casper 2.0 [`PackageHash`]) | no | yes |
/// | `contract-package-wasm` | `Contract` | - (casper-types 1.x) | no | yes |
///
/// - `from_str` and serde read exactly what an `Address` writes, so
///   `Address::from_str(&a.to_string())` and `Address::from_str(&a.to_formatted_string())` both
///   give back `a`.
/// - `new` is a `const fn` for literals; it also reads the two other forms of a package hash.
/// - `hash-` is read as a contract **package** hash: Odra stores a contract as
///   `Key::Hash(package hash)`.
/// - Anything else is an error: [`VmError::Deserialization`] from `from_str` and serde,
///   [`ExecutionError::AddressCreationFailed`] from `new`. That covers an unknown prefix, a hash
///   that is not 64 hex digits, and the forms of an entity or contract hash (`entity-contract-`,
///   `contract-`, `addressable-entity-`), which is not the package hash an `Address` holds.
/// - A zero hash (`hash-00…00`, `account-hash-00…00`) is a valid address for `new`, `from_str`,
///   serde and [`FromBytes`] (a contract may use it, e.g. to lock tokens).
///   `TryFrom<&[u8; 33]>` rejects it, for both variants, with [`AddressError::ZeroAddress`].
///
/// ```
/// use core::str::FromStr;
/// use odra_core::prelude::Address;
///
/// let hex = "0101010101010101010101010101010101010101010101010101010101010101";
/// let account = Address::from_str(&format!("account-hash-{hex}")).unwrap();
/// assert_eq!(account.to_formatted_string(), format!("entity-account-{hex}"));
/// assert_eq!(Address::from_str(&account.to_formatted_string()), Ok(account));
///
/// let contract = Address::from_str(&format!("hash-{hex}")).unwrap();
/// assert!(contract.is_contract());
/// assert_eq!(contract.to_formatted_string(), format!("contract-package-{hex}"));
/// assert!(Address::from_str(&format!("package-{hex}")).is_err());
/// assert!(Address::from_str(&format!("entity-contract-{hex}")).is_err());
///
/// const PACKAGE: &str =
///     "package-0101010101010101010101010101010101010101010101010101010101010101";
/// assert_eq!(Address::new(PACKAGE), Ok(contract));
/// ```
#[derive(PartialOrd, Ord, PartialEq, Eq, Hash, Clone, Copy, Debug)]
pub enum Address {
    /// Represents an account hash.
    Account(AccountHash),
    /// Represents a contract package hash.
    Contract(ContractPackageHash)
}

/// A trait for types that can be converted into an [`Address`].
pub trait Addressable {
    /// Returns a reference to the [`Address`] of the type.
    fn address(&self) -> Address;
}

impl Addressable for Address {
    fn address(&self) -> Address {
        *self
    }
}

impl Address {
    /// Creates a new `Address` from a string: a prefix followed by a 64-digit hex hash.
    ///
    /// Reads the forms [`Address::from_str`] reads (`account-hash-`, `entity-account-`, `hash-`,
    /// `contract-package-`) and two more forms of a contract package hash, `package-` and
    /// `contract-package-wasm`. Any other prefix, or a length that does not match the prefix,
    /// returns [`ExecutionError::AddressCreationFailed`].
    pub const fn new(input: &'static str) -> OdraResult<Self> {
        let src = input.as_bytes();
        if let Some(address) = parse_address(src, &GENERATED_FORMATS) {
            return Ok(address);
        }
        if let Some(address) = parse_address(src, &OTHER_FORMATS) {
            return Ok(address);
        }
        Err(OdraError::ExecutionError(
            ExecutionError::AddressCreationFailed
        ))
    }

    /// Returns the inner account hash if `self` is the `Account` variant.
    pub fn as_account_hash(&self) -> Option<&AccountHash> {
        if let Self::Account(v) = self {
            Some(v)
        } else {
            None
        }
    }

    /// Returns the inner contract hash if `self` is the `Contract` variant.
    pub fn as_contract_package_hash(&self) -> Option<&ContractPackageHash> {
        if let Self::Contract(v) = self {
            Some(v)
        } else {
            None
        }
    }

    /// Returns the inner contract hash as a [`PackageHash`].
    pub fn as_package_hash(&self) -> Option<PackageHash> {
        let cph = self.as_contract_package_hash()?.value();
        let ph = PackageHash::new(cph);
        Some(ph)
    }

    /// Returns the inner hash as a Key
    pub fn as_key(&self) -> Key {
        Key::from(*self)
    }

    /// Returns true if the address is a contract address.
    pub fn is_contract(&self) -> bool {
        self.as_contract_package_hash().is_some()
    }

    /// Returns the [`HashAddr`] of the address.
    pub fn value(&self) -> HashAddr {
        match self {
            Address::Account(account_hash) => account_hash.value(),
            Address::Contract(package_hash) => package_hash.value()
        }
    }

    /// Returns a formatted string representation of the address.
    pub fn to_formatted_string(&self) -> String {
        match self {
            Address::Account(_) => EntityAddr::Account(self.value()).to_formatted_string(),
            Address::Contract(contract_package_hash) => contract_package_hash.to_formatted_string()
        }
    }
}

impl From<PackageHash> for Address {
    fn from(package_hash: PackageHash) -> Self {
        let contract_package_hash = ContractPackageHash::new(package_hash.value());
        Self::Contract(contract_package_hash)
    }
}
impl From<ContractPackageHash> for Address {
    fn from(contract_package_hash: ContractPackageHash) -> Self {
        Self::Contract(contract_package_hash)
    }
}
impl From<AccountHash> for Address {
    fn from(account_hash: AccountHash) -> Self {
        Self::Account(account_hash)
    }
}

impl From<Address> for Key {
    fn from(address: Address) -> Self {
        match address {
            Address::Account(account_hash) => Key::Account(account_hash),
            Address::Contract(package_hash) => Key::Hash(package_hash.value())
        }
    }
}

impl TryFrom<Key> for Address {
    type Error = AddressError;

    fn try_from(key: Key) -> Result<Self, Self::Error> {
        match key {
            Key::Account(account_hash) => Ok(Self::from(account_hash)),
            Key::Hash(hash_addr) => Ok(Self::from(PackageHash::new(hash_addr))),
            _ => Err(AddressError::AddressCreationError)
        }
    }
}

impl From<PublicKey> for Address {
    fn from(public_key: PublicKey) -> Self {
        Self::Account(public_key.to_account_hash())
    }
}

impl CLTyped for Address {
    fn cl_type() -> CLType {
        CLType::Key
    }
}

impl ToBytes for Address {
    fn to_bytes(&self) -> Result<Vec<u8>, bytesrepr::Error> {
        Key::from(*self).to_bytes()
    }

    fn serialized_length(&self) -> usize {
        Key::from(*self).serialized_length()
    }
}

impl FromBytes for Address {
    fn from_bytes(bytes: &[u8]) -> Result<(Self, &[u8]), bytesrepr::Error> {
        let (key, remainder) = Key::from_bytes(bytes)?;

        let address = match key {
            Key::Account(account_hash) => Address::Account(account_hash),
            Key::Hash(raw_contract_package_hash) => {
                Address::Contract(ContractPackageHash::new(raw_contract_package_hash))
            }
            _ => return Err(bytesrepr::Error::Formatting)
        };

        Ok((address, remainder))
    }
}

impl TryFrom<&[u8; 33]> for Address {
    type Error = AddressError;
    fn try_from(value: &[u8; 33]) -> Result<Self, Self::Error> {
        let address = Address::from_bytes(value)
            .map(|(address, _)| address)
            .map_err(|_| AddressError::AddressCreationError)?;
        // The first byte is the key tag, so check the hash: a zero contract package hash is as
        // much a zero address as a zero account hash.
        if address.value() == [0u8; 32] {
            Err(AddressError::ZeroAddress)
        } else {
            Ok(address)
        }
    }
}

/// Reads the forms an [`Address`] writes itself in: `account-hash-` and `hash-` ([`ToString`],
/// serde) and `entity-account-` and `contract-package-` ([`Address::to_formatted_string`]).
impl FromStr for Address {
    type Err = OdraError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        parse_address(s.as_bytes(), &GENERATED_FORMATS)
            .ok_or(OdraError::VmError(VmError::Deserialization))
    }
}

#[allow(clippy::to_string_trait_impl)]
impl ToString for Address {
    fn to_string(&self) -> String {
        Key::from(*self).to_formatted_string()
    }
}

impl Serialize for Address {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let s = self.to_string();
        serializer.serialize_str(&s)
    }
}

impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Address::from_str(&s).map_err(|_| serde::de::Error::custom("Address deserialization error"))
    }
}

impl From<Caller> for Address {
    fn from(value: Caller) -> Self {
        match value {
            Caller::Initiator { account_hash } => Address::from(account_hash),
            Caller::Entity { package_hash, .. } => Address::from(package_hash),
            Caller::SmartContract {
                contract_hash: _contract_hash,
                contract_package_hash
            } => Address::Contract(contract_package_hash)
        }
    }
}

/// Reads `<prefix><64 hex digits>` for the first of `formats` whose prefix and length match.
const fn parse_address(src: &[u8], formats: &[(&[u8], AddressKind)]) -> Option<Address> {
    let mut i = 0;
    while i < formats.len() {
        let (prefix, kind) = formats[i];
        if src.len() == prefix.len() + ADDRESS_HASH_LENGTH && starts_with(src, prefix) {
            return match decode_base16(src) {
                Ok(hash) => Some(match kind {
                    AddressKind::Account => Address::Account(AccountHash::new(hash)),
                    AddressKind::Contract => Address::Contract(ContractPackageHash::new(hash))
                }),
                Err(_) => None
            };
        }
        i += 1;
    }
    None
}

const fn starts_with(src: &[u8], prefix: &[u8]) -> bool {
    if src.len() < prefix.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if src[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn decode_base16(input: &[u8]) -> Result<[u8; 32], &'static str> {
    // fail fast if the input is too short
    let input_len = input.len();
    if input_len < ADDRESS_HASH_LENGTH {
        return Err("Input too short");
    }
    // An address is always 32 bytes long.
    let mut output = [0u8; 32];
    let mut i = 0;
    let mut j = 0;
    // In a const fn, we can't use a for loop.
    // We consider only the last 64 characters of the input.
    while i < 64 {
        let high_value = match hex_char_to_value(input[input_len - ADDRESS_HASH_LENGTH + i]) {
            Ok(v) => v,
            Err(e) => return Err(e)
        };

        let low_value = match hex_char_to_value(input[input_len - ADDRESS_HASH_LENGTH + i + 1]) {
            Ok(v) => v,
            Err(e) => return Err(e)
        };

        output[j] = (high_value << 4) | low_value;
        i += 2;
        j += 1;
    }

    Ok(output)
}

const fn hex_char_to_value(c: u8) -> Result<u8, &'static str> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err("Invalid character in input")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use casper_types::system::Caller;
    use casper_types::EraId;

    // TODO: casper-types > 1.5.0 will have prefix fixed.
    const PACKAGE_HASH: &str =
        "package-7ba9daac84bebee8111c186588f21ebca35550b6cf1244e71768bd871938be6a";
    const ACCOUNT_HASH: &str =
        "account-hash-3b4ffcfb21411ced5fc1560c3f6ffed86f4885e5ea05cde49d90962a48a14d95";
    const CONTRACT_HASH: &str =
        "hash-7ba9daac84bebee8111c186588f21ebca35550b6cf1244e71768bd871938be6a";

    fn mock_account_hash() -> AccountHash {
        AccountHash::from_formatted_str(ACCOUNT_HASH).unwrap()
    }

    fn mock_contract_package_hash() -> ContractPackageHash {
        let ph = PackageHash::from_formatted_str(PACKAGE_HASH).unwrap();
        ContractPackageHash::new(ph.value())
    }

    #[test]
    fn test_casper_address_new() {
        let address = Address::new(PACKAGE_HASH).unwrap();
        assert!(address.is_contract());
        assert_eq!(
            address.as_contract_package_hash().unwrap(),
            &mock_contract_package_hash()
        );

        let address = Address::new(ACCOUNT_HASH).unwrap();
        assert!(!address.is_contract());
        assert_eq!(address.as_account_hash().unwrap(), &mock_account_hash());

        let address = Address::new(CONTRACT_HASH).unwrap();
        assert!(address.is_contract());
    }

    #[test]
    fn contract_package_hash_from_str() {
        let valid_prefix =
            "account-hash-0000000000000000000000000000000000000000000000000000000000000000";
        assert!(Address::new(valid_prefix).is_ok());

        let invalid_prefix =
            "account-hash0000000000000000000000000000000000000000000000000000000000000000";
        assert!(Address::new(invalid_prefix).is_err());

        let short_addr =
            "account-hash-00000000000000000000000000000000000000000000000000000000000000";
        assert!(Address::new(short_addr).is_err());

        let long_addr =
            "account-hash-000000000000000000000000000000000000000000000000000000000000000000";
        assert!(Address::new(long_addr).is_err());

        let invalid_hex =
            "account-hash-000000000000000000000000000000000000000000000000000000000000000g";
        assert!(Address::new(invalid_hex).is_err());
    }

    #[test]
    fn test_casper_address_account_hash_conversion() {
        let account_hash = mock_account_hash();

        // It is possible to convert Address back to AccountHash.
        let casper_address = Address::from(account_hash);
        assert_eq!(casper_address.as_account_hash().unwrap(), &account_hash);

        // It is not possible to convert Address to PackageHash.
        assert!(casper_address.as_contract_package_hash().is_none());

        // And it is not a contract.
        assert!(!casper_address.is_contract());

        test_casper_address_conversions(casper_address);
    }

    #[test]
    fn test_casper_address_contract_package_hash_conversion() {
        let package_hash = mock_contract_package_hash();
        let casper_address = Address::from(package_hash);

        // It is possible to convert Address back to .
        assert_eq!(
            casper_address.as_contract_package_hash().unwrap(),
            &package_hash
        );

        // It is not possible to convert Address to AccountHash.
        assert!(casper_address.as_account_hash().is_none());

        // And it is a contract.
        assert!(casper_address.is_contract());

        test_casper_address_conversions(casper_address);
    }

    fn test_casper_address_conversions(casper_address: Address) {
        // It can be converted into a Key and back to Address.
        let key = Key::from(casper_address);
        let restored = Address::try_from(key);
        assert_eq!(restored.unwrap(), casper_address);

        // It can be converted into bytes and back.
        let bytes = casper_address.to_bytes().unwrap();
        let (restored, rest) = Address::from_bytes(&bytes).unwrap();
        assert!(rest.is_empty());
        assert_eq!(restored, casper_address);
    }

    #[test]
    fn test_casper_address_from_to_string() {
        let address = Address::from_str(CONTRACT_HASH).unwrap();
        assert!(address.is_contract());
        assert_eq!(&address.to_string(), CONTRACT_HASH);

        let address = Address::from_str(ACCOUNT_HASH).unwrap();
        assert!(!address.is_contract());
        assert_eq!(&address.to_string(), ACCOUNT_HASH);

        assert_eq!(
            Address::from_str(PACKAGE_HASH).unwrap_err(),
            OdraError::VmError(VmError::Deserialization)
        )
    }

    #[test]
    fn test_from_key_fails() {
        let key = Key::EraInfo(EraId::from(42));
        assert_eq!(
            Address::try_from(key).unwrap_err(),
            AddressError::AddressCreationError
        );
    }

    #[test]
    fn test_address_serde_roundtrip() {
        // Test Account serialization.
        let address_json = format!("\"{}\"", ACCOUNT_HASH);
        let address = Address::from_str(ACCOUNT_HASH).unwrap();
        let serialized = serde_json::to_string(&address).unwrap();
        assert_eq!(serialized, address_json);

        // Test Account deserialization.
        let deserialized: Address = serde_json::from_str(&address_json).unwrap();
        assert_eq!(deserialized, address);

        // Test Account serialization roundtrip.
        let serialized = serde_json::to_string(&address).unwrap();
        let deserialized: Address = serde_json::from_str(&serialized).unwrap();
        assert_eq!(deserialized, address);

        // Test Contract serialization.
        let address_json = format!("\"{}\"", CONTRACT_HASH);
        let address = Address::from_str(CONTRACT_HASH).unwrap();
        let serialized = serde_json::to_string(&address).unwrap();
        assert_eq!(serialized, address_json);

        // Test Contract deserialization.
        let deserialized: Address = serde_json::from_str(&address_json).unwrap();
        assert_eq!(deserialized, address);

        // Test Contract serialization roundtrip.
        let serialized = serde_json::to_string(&address).unwrap();
        let deserialized: Address = serde_json::from_str(&serialized).unwrap();
        assert_eq!(deserialized, address);
    }

    #[test]
    fn test_address_from_caller() {
        let account_hash = mock_account_hash();
        let address = Address::from(account_hash);
        let caller = Caller::Initiator { account_hash };
        assert_eq!(address, caller.into());

        let package_hash = mock_contract_package_hash();
        let address = Address::from(package_hash);
        let package_hash = PackageHash::new(package_hash.value());
        let caller = Caller::Entity {
            package_hash,
            entity_addr: EntityAddr::SmartContract(package_hash.value())
        };
        assert_eq!(address, caller.into());
    }

    #[test]
    fn formatted_string_parses_back() {
        let account = Address::Account(AccountHash::new([0xab; 32]));
        let contract = Address::Contract(ContractPackageHash::new([0xcd; 32]));
        for address in [account, contract] {
            assert_eq!(
                Address::from_str(&address.to_formatted_string()),
                Ok(address)
            );
            assert_eq!(Address::from_str(&address.to_string()), Ok(address));
        }
    }

    #[test]
    fn from_str_reads_only_the_forms_an_address_writes() {
        let account = Address::Account(AccountHash::new([0xab; 32]));
        let contract = Address::Contract(ContractPackageHash::new([0xcd; 32]));
        let ab = "ab".repeat(32);
        let cd = "cd".repeat(32);
        assert_eq!(
            Address::from_str(&format!("account-hash-{ab}")),
            Ok(account)
        );
        assert_eq!(
            Address::from_str(&format!("entity-account-{ab}")),
            Ok(account)
        );
        assert_eq!(Address::from_str(&format!("hash-{cd}")), Ok(contract));
        assert_eq!(
            Address::from_str(&format!("contract-package-{cd}")),
            Ok(contract)
        );

        let err = Err(OdraError::VmError(VmError::Deserialization));
        // Read by `Address::new` only.
        assert_eq!(Address::from_str(&format!("package-{cd}")), err);
        assert_eq!(
            Address::from_str(&format!("contract-package-wasm{cd}")),
            err
        );
        // An entity or contract hash is not a package hash.
        assert_eq!(Address::from_str(&format!("entity-contract-{cd}")), err);
        assert_eq!(Address::from_str(&format!("contract-{cd}")), err);
        // Not an address.
        assert_eq!(Address::from_str(&format!("uref-{cd}-007")), err);
        assert_eq!(Address::from_str(&format!("hash-{}", "cd".repeat(31))), err);
        assert_eq!(Address::from_str(&format!("hash-{cd}cd")), err);
        assert_eq!(
            Address::from_str(&format!("hash-{}zz", "cd".repeat(31))),
            err
        );
    }

    #[test]
    fn serde_reads_the_formatted_string() {
        let address = Address::Account(AccountHash::new([0xab; 32]));
        let json = format!("\"{}\"", address.to_formatted_string());
        assert_eq!(serde_json::from_str::<Address>(&json).unwrap(), address);
    }

    macro_rules! hash_01 {
        () => {
            "0101010101010101010101010101010101010101010101010101010101010101"
        };
    }

    // `Address::new` runs at compile time in a const; an unknown prefix is an `Err` value there,
    // not a compile error.
    const OWNER: OdraResult<Address> = Address::new(concat!("entity-account-", hash_01!()));
    const TYPO: OdraResult<Address> = Address::new(concat!("account_hash-", hash_01!()));

    #[test]
    fn new_reads_every_known_prefix() {
        let account = Address::Account(AccountHash::new([1; 32]));
        let contract = Address::Contract(ContractPackageHash::new([1; 32]));
        assert_eq!(OWNER, Ok(account));
        assert!(TYPO.is_err());
        assert_eq!(
            Address::new(concat!("account-hash-", hash_01!())),
            Ok(account)
        );
        assert_eq!(
            Address::new(concat!("entity-account-", hash_01!())),
            Ok(account)
        );
        assert_eq!(Address::new(concat!("hash-", hash_01!())), Ok(contract));
        assert_eq!(
            Address::new(concat!("contract-package-", hash_01!())),
            Ok(contract)
        );
        assert_eq!(Address::new(concat!("package-", hash_01!())), Ok(contract));
        assert_eq!(
            Address::new(concat!("contract-package-wasm", hash_01!())),
            Ok(contract)
        );
    }

    #[test]
    fn new_rejects_an_unknown_prefix_of_a_known_length() {
        let err = Err(OdraError::ExecutionError(
            ExecutionError::AddressCreationFailed
        ));
        // The lengths of `account-hash-`, `entity-account-`, `hash-`, `contract-package-`,
        // `package-` and `contract-package-wasm`.
        assert_eq!(Address::new(concat!("xxxxxxxxxxxxx", hash_01!())), err);
        assert_eq!(Address::new(concat!("xxxxxxxxxxxxxxx", hash_01!())), err);
        assert_eq!(Address::new(concat!("xxxxx", hash_01!())), err);
        assert_eq!(Address::new(concat!("xxxxxxxxxxxxxxxxx", hash_01!())), err);
        assert_eq!(Address::new(concat!("xxxxxxxx", hash_01!())), err);
        assert_eq!(
            Address::new(concat!("xxxxxxxxxxxxxxxxxxxxx", hash_01!())),
            err
        );
        // A known prefix at the length of another one.
        assert_eq!(Address::new(concat!("hash-", "xxx", hash_01!())), err);
        assert_eq!(Address::new(concat!("account-hash", "x", hash_01!())), err);
        assert_eq!(Address::new(concat!("acount-hash-", "x", hash_01!())), err);
        assert_eq!(Address::new(concat!("contract-hash", hash_01!())), err);
        assert_eq!(Address::new(concat!("entity-contract-", hash_01!())), err);
    }

    #[test]
    fn from_33_bytes_rejects_a_zero_contract_package_hash() {
        // Tag 1 is `Key::Hash`, the rest is a zero hash.
        let mut bytes = [0u8; 33];
        bytes[0] = 1;
        assert_eq!(Address::try_from(&bytes), Err(AddressError::ZeroAddress));

        let mut hash = [0u8; 32];
        hash[31] = 1;
        bytes[32] = 1;
        assert_eq!(
            Address::try_from(&bytes),
            Ok(Address::Contract(ContractPackageHash::new(hash)))
        );

        // The zero account stays rejected.
        assert_eq!(
            Address::try_from(&[0u8; 33]),
            Err(AddressError::ZeroAddress)
        );
    }

    #[test]
    fn a_zero_hash_parses_from_a_string() {
        // Only the 33-byte conversion rejects a zero hash: a contract may use a zero address on
        // purpose, e.g. to lock tokens (casper-trade's `zero_address()`).
        let zeros = "00".repeat(32);
        assert_eq!(
            Address::from_str(&format!("hash-{zeros}")),
            Ok(Address::Contract(ContractPackageHash::new([0; 32])))
        );
        assert_eq!(
            Address::from_str(&format!("account-hash-{zeros}")),
            Ok(Address::Account(AccountHash::new([0; 32])))
        );
    }
}
