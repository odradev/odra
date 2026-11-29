use casper_types::bytesrepr::Error as BytesReprError;
use casper_types::{CLType, CLValueError};
use core::any::Any;

use crate::arithmetic::ArithmeticsError;
use crate::prelude::*;
use crate::VmError::Serialization;

/// The name of the generic Casper error used in Odra framework.
/// When we get an error from the Casper VM, we use this name to represent it,
/// because the Casper VM does not provide a specific error name, but the code
/// only.
pub const CASPER_ERROR_GENERIC_NAME: &str = "CasperExecError";

/// General error type in Odra framework
#[repr(u16)]
#[derive(Clone, Debug, PartialEq)]
pub enum OdraError {
    /// An error that can occur during smart contract execution
    ExecutionError(ExecutionError),
    /// An internal virtual machine error
    VmError(VmError)
}

impl OdraError {
    /// Returns the error code.
    pub fn code(&self) -> u16 {
        match self {
            OdraError::ExecutionError(e) => e.code(),
            OdraError::VmError(_e) => 0
        }
    }

    #[cfg(target_arch = "wasm32")]
    /// Creates a new user error with a given code.
    pub fn user(code: u16) -> Self {
        if code >= ExecutionError::UserErrorTooHigh.code() {
            ExecutionError::UserErrorTooHigh.into()
        } else {
            ExecutionError::User(code).into()
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Creates a new user error with a given code.
    pub fn user(code: u16, msg: &str) -> Self {
        if code >= ExecutionError::UserErrorTooHigh.code() {
            ExecutionError::UserErrorTooHigh.into()
        } else {
            ExecutionError::User(UserError {
                code,
                message: msg.to_string()
            })
            .into()
        }
    }
}

impl From<ArithmeticsError> for ExecutionError {
    fn from(error: ArithmeticsError) -> Self {
        match error {
            ArithmeticsError::AdditionOverflow => Self::AdditionOverflow,
            ArithmeticsError::SubtractingOverflow => Self::SubtractionOverflow,
            ArithmeticsError::ConversionError => Self::ConversionError
        }
    }
}

impl From<ArithmeticsError> for OdraError {
    fn from(error: ArithmeticsError) -> Self {
        Into::<ExecutionError>::into(error).into()
    }
}

impl From<Box<dyn Any + Send>> for OdraError {
    fn from(_: Box<dyn Any + Send>) -> Self {
        OdraError::VmError(VmError::Panic)
    }
}

impl From<casper_types::bytesrepr::Error> for ExecutionError {
    fn from(error: casper_types::bytesrepr::Error) -> Self {
        match error {
            casper_types::bytesrepr::Error::EarlyEndOfStream => Self::EarlyEndOfStream,
            casper_types::bytesrepr::Error::Formatting => Self::Formatting,
            casper_types::bytesrepr::Error::LeftOverBytes => Self::LeftOverBytes,
            casper_types::bytesrepr::Error::OutOfMemory => Self::OutOfMemory,
            casper_types::bytesrepr::Error::NotRepresentable => Self::NotRepresentable,
            casper_types::bytesrepr::Error::ExceededRecursionDepth => Self::ExceededRecursionDepth,
            _ => Self::Formatting
        }
    }
}

/// An error that can occur during smart contract execution
///
/// It is represented by an error code and a human-readable message.
///
/// Errors codes 0..64534 are available for the user to define custom error
/// in smart contracts.
/// 64535 code (`MaxUserError`) is the upper bound of the custom error code space and
/// 64536 (`UserErrorTooHigh`) is reported when a custom error exceeds it.
///
/// The rest of codes 64537..[u16::MAX](u16::MAX) are used internally by the framework.
/// The on-chain code of an internal error is `64536 + discriminant`.
#[repr(u16)]
#[derive(Clone, Debug, PartialEq)]
pub enum ExecutionError {
    /// Unwrap error.
    UnwrapError = 1,
    /// Something unexpected happened.
    UnexpectedError = 2,
    /// Addition overflow
    AdditionOverflow = 100,
    /// Subtraction overflow
    SubtractionOverflow = 101,
    /// Method does not accept deposit
    NonPayable = 102,
    /// Can't transfer tokens to contract.
    TransferToContract = 103,
    /// Reentrant call detected
    ReentrantCall = 104,
    /// Contract already installed
    CannotOverrideKeys = 105,
    /// Unknown constructor
    UnknownConstructor = 106,
    /// Native transfer error
    NativeTransferError = 107,
    /// Index out of bounds
    IndexOutOfBounds = 108,
    /// Tried to construct a zero address.
    ZeroAddress = 109,
    /// Address creation failed
    AddressCreationFailed = 110,
    /// Early end of stream - deserialization error
    EarlyEndOfStream = 111,
    /// Formatting error - deserialization error
    Formatting = 112,
    /// Left over bytes - deserialization error
    LeftOverBytes = 113,
    /// Out of memory
    OutOfMemory = 114,
    /// Not representable
    NotRepresentable = 115,
    /// Exceeded recursion depth
    ExceededRecursionDepth = 116,
    /// Key not found
    KeyNotFound = 117,
    /// Could not deserialize signature
    CouldNotDeserializeSignature = 118,
    /// Type mismatch
    TypeMismatch = 119,
    /// Could not sign message
    CouldNotSignMessage = 120,
    /// Empty dictionary name
    EmptyDictionaryName = 121,
    /// Calling a contract with missing entrypoint arguments.
    MissingArg = 122,
    /// Reading the address from the storage failed.
    MissingAddress = 123,
    /// Out of gas error
    OutOfGas = 124,
    /// MainPurse error
    MainPurseError = 125,
    /// Conversion error
    ConversionError = 126,
    /// Couldn't deploy the contract
    #[cfg(target_arch = "wasm32")]
    ContractDeploymentError = 127,
    /// Couldn't deploy the contract
    #[cfg(not(target_arch = "wasm32"))]
    ContractDeploymentError(String) = 127,
    /// Couldn't extract caller info
    CannotExtractCallerInfo = 128,
    /// Upgrading a contract that is not installed.
    ContractNotInstalled = 129,
    /// Upgrading a contract without previous version
    UpgradingWithoutPreviousVersion = 130,
    /// Upgrading not a contract
    UpgradingNotAContract = 131,
    /// Upgrading a contract with a schema that does not match the previous version.
    SchemaMismatch = 132,
    /// Cannot disable a previous version of a contract.
    CannotDisablePreviousVersion = 133,
    /// Cannot upgrade a contract without an upgrade function.
    CannotUpgradeWithoutUpgrade = 134,
    /// Factory module function should not be called directly.
    FactoryModuleCall = 135,
    /// Cannot get an immediate caller
    CannotGetAnImmediateCaller = 136,
    /// Path index out of bounds.
    PathIndexOutOfBounds = 137,
    /// A named argument is present but cannot be read as the expected type.
    InvalidArg = 138,
    /// Maximum code for user errors
    MaxUserError = 64535,
    /// User error too high. The code should be in range 0..32767.
    UserErrorTooHigh = 64536,
    /// User error
    #[cfg(target_arch = "wasm32")]
    User(u16),
    #[cfg(not(target_arch = "wasm32"))]
    /// User error
    User(UserError)
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct UserError {
    code: u16,
    message: String
}

#[cfg(not(target_arch = "wasm32"))]
impl PartialEq for UserError {
    fn eq(&self, other: &Self) -> bool {
        if self.message == CASPER_ERROR_GENERIC_NAME || other.message == CASPER_ERROR_GENERIC_NAME {
            return self.code == other.code;
        }
        // Compare both code and message for equality
        self.code == other.code && self.message == other.message
    }
}

impl ExecutionError {
    /// Returns the error code.
    pub fn code(&self) -> u16 {
        unsafe {
            match self {
                #[cfg(target_arch = "wasm32")]
                ExecutionError::User(code) => *code,
                #[cfg(not(target_arch = "wasm32"))]
                ExecutionError::User(UserError { code, .. }) => *code,
                ExecutionError::MaxUserError => 64535,
                ExecutionError::UserErrorTooHigh => 64536,
                _ => ExecutionError::UserErrorTooHigh.code() + *(self as *const Self as *const u16)
            }
        }
    }

    /// Returns the Odra error with the given [code](Self::code), or `None` if the code is a user
    /// error code or no Odra error this version knows of.
    ///
    /// The code of a [ContractDeploymentError](Self::ContractDeploymentError) carries no message,
    /// it comes back empty.
    pub fn from_code(code: u16) -> Option<Self> {
        use ExecutionError::*;
        let error = match code {
            64535 => MaxUserError,
            64536 => UserErrorTooHigh,
            _ => match code.checked_sub(ExecutionError::UserErrorTooHigh.code())? {
                1 => UnwrapError,
                2 => UnexpectedError,
                100 => AdditionOverflow,
                101 => SubtractionOverflow,
                102 => NonPayable,
                103 => TransferToContract,
                104 => ReentrantCall,
                105 => CannotOverrideKeys,
                106 => UnknownConstructor,
                107 => NativeTransferError,
                108 => IndexOutOfBounds,
                109 => ZeroAddress,
                110 => AddressCreationFailed,
                111 => EarlyEndOfStream,
                112 => Formatting,
                113 => LeftOverBytes,
                114 => OutOfMemory,
                115 => NotRepresentable,
                116 => ExceededRecursionDepth,
                117 => KeyNotFound,
                118 => CouldNotDeserializeSignature,
                119 => TypeMismatch,
                120 => CouldNotSignMessage,
                121 => EmptyDictionaryName,
                122 => MissingArg,
                123 => MissingAddress,
                124 => OutOfGas,
                125 => MainPurseError,
                126 => ConversionError,
                #[cfg(target_arch = "wasm32")]
                127 => ContractDeploymentError,
                #[cfg(not(target_arch = "wasm32"))]
                127 => ContractDeploymentError(String::new()),
                128 => CannotExtractCallerInfo,
                129 => ContractNotInstalled,
                130 => UpgradingWithoutPreviousVersion,
                131 => UpgradingNotAContract,
                132 => SchemaMismatch,
                133 => CannotDisablePreviousVersion,
                134 => CannotUpgradeWithoutUpgrade,
                135 => FactoryModuleCall,
                136 => CannotGetAnImmediateCaller,
                137 => PathIndexOutOfBounds,
                138 => InvalidArg,
                _ => return None
            }
        };
        Some(error)
    }
}

impl From<ExecutionError> for OdraError {
    fn from(error: ExecutionError) -> Self {
        Self::ExecutionError(error)
    }
}

/// An internal virtual machine error
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VmError {
    /// Failed to serialize a value.
    Serialization,
    /// Failed to deserialize a value.
    Deserialization,
    /// Exceeded the account balance
    BalanceExceeded,
    /// Non existing host entrypoint was called.
    NoSuchMethod(String),
    /// Accessing a contract with an invalid address.
    InvalidContractAddress,
    /// Error calling a host function in a wrong context.
    InvalidContext,
    /// Calling a contract with a wrong argument type.
    TypeMismatch {
        /// Expected type.
        expected: CLType,
        /// Found type.
        found: CLType
    },
    /// Non-specified error with a custom message.
    Other(String),
    /// Unspecified error.
    Panic
}

/// Error that can occur while operating on a collection.
pub enum CollectionError {
    /// The requested index is bigger than the max collection index.
    IndexOutOfBounds
}

impl From<CollectionError> for ExecutionError {
    fn from(error: CollectionError) -> Self {
        match error {
            CollectionError::IndexOutOfBounds => Self::IndexOutOfBounds
        }
    }
}

impl From<CollectionError> for OdraError {
    fn from(error: CollectionError) -> Self {
        Into::<ExecutionError>::into(error).into()
    }
}

/// Error that can occur while operating on an Address.
#[derive(Clone, Debug, PartialEq)]
pub enum AddressError {
    /// Tried to construct a zero address.
    ZeroAddress,
    /// Tried to construct an address and failed.
    AddressCreationError
}

impl From<AddressError> for ExecutionError {
    fn from(error: AddressError) -> Self {
        match error {
            AddressError::ZeroAddress => Self::ZeroAddress,
            AddressError::AddressCreationError => Self::AddressCreationFailed
        }
    }
}

impl From<AddressError> for OdraError {
    fn from(error: AddressError) -> Self {
        Into::<ExecutionError>::into(error).into()
    }
}

/// Event-related errors.
#[derive(Debug, PartialEq, Eq, PartialOrd)]
pub enum EventError {
    /// The type of event is different from expected.
    UnexpectedType(String),
    /// Index of the event is out of bounds.
    IndexOutOfBounds,
    /// Formatting error while deserializing.
    Formatting,
    /// Unexpected error while deserializing.
    Parsing,
    /// Could not extract event name.
    CouldntExtractName,
    /// Could not extract event data.
    CouldntExtractEventData,
    /// Contract doesn't support CES events.
    ContractDoesntSupportEvents,
    /// Tried to query event for a non-contract entity.
    TriedToQueryEventForNonContract
}

/// Represents the result of a contract call.
pub type OdraResult<T> = Result<T, OdraError>;

impl From<CLValueError> for OdraError {
    fn from(error: CLValueError) -> Self {
        match error {
            CLValueError::Serialization(_) => OdraError::VmError(Serialization),
            CLValueError::Type(cl_type_mismatch) => OdraError::VmError(VmError::TypeMismatch {
                expected: cl_type_mismatch.expected.clone(),
                found: cl_type_mismatch.found.clone()
            })
        }
    }
}

impl From<BytesReprError> for OdraError {
    fn from(error: BytesReprError) -> Self {
        match error {
            BytesReprError::EarlyEndOfStream => ExecutionError::EarlyEndOfStream,
            BytesReprError::Formatting => ExecutionError::Formatting,
            BytesReprError::LeftOverBytes => ExecutionError::LeftOverBytes,
            BytesReprError::OutOfMemory => ExecutionError::OutOfMemory,
            BytesReprError::NotRepresentable => ExecutionError::NotRepresentable,
            BytesReprError::ExceededRecursionDepth => ExecutionError::ExceededRecursionDepth,
            // `bytesrepr::Error` is `#[non_exhaustive]`; every variant that exists today is listed.
            _ => ExecutionError::Formatting
        }
        .into()
    }
}

impl From<anyhow::Error> for OdraError {
    fn from(value: anyhow::Error) -> Self {
        OdraError::VmError(VmError::Other(value.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::ExecutionError::{self, *};
    use super::UserError;
    use crate::prelude::*;

    #[test]
    fn every_odra_error_is_found_by_its_code() {
        for error in every_odra_error() {
            assert_eq!(ExecutionError::from_code(error.code()), Some(error));
        }
    }

    #[test]
    fn user_and_unknown_codes_are_not_odra_errors() {
        assert_eq!(ExecutionError::from_code(0), None);
        assert_eq!(ExecutionError::from_code(1), None);
        assert_eq!(ExecutionError::from_code(60_000), None);
        assert_eq!(ExecutionError::from_code(65_535), None);
    }

    /// Every error but the user error. The match stops compiling when a variant is added: add it
    /// here and to [ExecutionError::from_code].
    fn every_odra_error() -> Vec<ExecutionError> {
        let errors = vec![
            UnwrapError,
            UnexpectedError,
            AdditionOverflow,
            SubtractionOverflow,
            NonPayable,
            TransferToContract,
            ReentrantCall,
            CannotOverrideKeys,
            UnknownConstructor,
            NativeTransferError,
            IndexOutOfBounds,
            ZeroAddress,
            AddressCreationFailed,
            EarlyEndOfStream,
            Formatting,
            LeftOverBytes,
            OutOfMemory,
            NotRepresentable,
            ExceededRecursionDepth,
            KeyNotFound,
            CouldNotDeserializeSignature,
            TypeMismatch,
            CouldNotSignMessage,
            EmptyDictionaryName,
            MissingArg,
            MissingAddress,
            OutOfGas,
            MainPurseError,
            ConversionError,
            ContractDeploymentError(String::new()),
            CannotExtractCallerInfo,
            ContractNotInstalled,
            UpgradingWithoutPreviousVersion,
            UpgradingNotAContract,
            SchemaMismatch,
            CannotDisablePreviousVersion,
            CannotUpgradeWithoutUpgrade,
            FactoryModuleCall,
            CannotGetAnImmediateCaller,
            PathIndexOutOfBounds,
            InvalidArg,
            MaxUserError,
            UserErrorTooHigh,
        ];
        for error in &errors {
            match error {
                UnwrapError
                | UnexpectedError
                | AdditionOverflow
                | SubtractionOverflow
                | NonPayable
                | TransferToContract
                | ReentrantCall
                | CannotOverrideKeys
                | UnknownConstructor
                | NativeTransferError
                | IndexOutOfBounds
                | ZeroAddress
                | AddressCreationFailed
                | EarlyEndOfStream
                | Formatting
                | LeftOverBytes
                | OutOfMemory
                | NotRepresentable
                | ExceededRecursionDepth
                | KeyNotFound
                | CouldNotDeserializeSignature
                | TypeMismatch
                | CouldNotSignMessage
                | EmptyDictionaryName
                | MissingArg
                | MissingAddress
                | OutOfGas
                | MainPurseError
                | ConversionError
                | ContractDeploymentError(_)
                | CannotExtractCallerInfo
                | ContractNotInstalled
                | UpgradingWithoutPreviousVersion
                | UpgradingNotAContract
                | SchemaMismatch
                | CannotDisablePreviousVersion
                | CannotUpgradeWithoutUpgrade
                | FactoryModuleCall
                | CannotGetAnImmediateCaller
                | PathIndexOutOfBounds
                | InvalidArg
                | MaxUserError
                | UserErrorTooHigh
                | User(UserError { .. }) => {}
            }
        }
        errors
    }

    use super::{AddressError, CollectionError, OdraError, VmError, CASPER_ERROR_GENERIC_NAME};
    use crate::arithmetic::ArithmeticsError;
    use casper_types::bytesrepr::Error as BytesReprError;
    use casper_types::{CLType, CLTypeMismatch, CLValueError};

    fn user_error(code: u16, message: &str) -> UserError {
        UserError {
            code,
            message: message.to_string()
        }
    }

    #[test]
    fn a_vm_error_has_code_zero() {
        assert_eq!(OdraError::VmError(VmError::Panic).code(), 0);
        assert_eq!(OdraError::from(ReentrantCall).code(), ReentrantCall.code());
    }

    #[test]
    fn a_user_error_code_must_be_below_user_error_too_high() {
        let too_high = UserErrorTooHigh.code();
        assert_eq!(OdraError::user(too_high, "x"), UserErrorTooHigh.into());
        assert_eq!(
            OdraError::user(too_high - 1, "x"),
            User(user_error(too_high - 1, "x")).into()
        );
    }

    #[test]
    fn a_user_error_equals_another_by_code_and_message() {
        assert_eq!(user_error(1, "a"), user_error(1, "a"));
        assert_ne!(user_error(1, "a"), user_error(1, "b"));
        assert_ne!(user_error(1, "a"), user_error(2, "a"));
        // A Casper error carries only the code: it equals any message with that code.
        assert_eq!(user_error(1, CASPER_ERROR_GENERIC_NAME), user_error(1, "a"));
        assert_eq!(user_error(1, "a"), user_error(1, CASPER_ERROR_GENERIC_NAME));
        assert_ne!(user_error(1, CASPER_ERROR_GENERIC_NAME), user_error(2, "a"));
    }

    #[test]
    fn conversions_keep_the_kind_of_error() {
        assert_eq!(
            OdraError::from(ArithmeticsError::SubtractingOverflow),
            SubtractionOverflow.into()
        );
        assert_eq!(
            ExecutionError::from(BytesReprError::LeftOverBytes),
            LeftOverBytes
        );
        assert_eq!(
            OdraError::from(BytesReprError::EarlyEndOfStream),
            EarlyEndOfStream.into()
        );
        assert_eq!(
            OdraError::from(AddressError::ZeroAddress),
            ZeroAddress.into()
        );
        assert_eq!(
            OdraError::from(CollectionError::IndexOutOfBounds),
            IndexOutOfBounds.into()
        );
        assert_eq!(
            OdraError::from(CLValueError::Serialization(BytesReprError::Formatting)),
            OdraError::VmError(VmError::Serialization)
        );
        assert_eq!(
            OdraError::from(CLValueError::Type(CLTypeMismatch {
                expected: CLType::U8,
                found: CLType::Bool
            })),
            OdraError::VmError(VmError::TypeMismatch {
                expected: CLType::U8,
                found: CLType::Bool
            })
        );
        assert_eq!(
            OdraError::from(anyhow::anyhow!("boom")),
            OdraError::VmError(VmError::Other("boom".to_string()))
        );
    }

    #[test]
    fn a_user_error_has_its_own_code() {
        assert_eq!(OdraError::user(5, "x").code(), 5);
        assert_eq!(OdraError::user(0, "x").code(), 0);
    }
}
