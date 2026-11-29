use casper_types::{
    account::{AddKeyFailure, RemoveKeyFailure, SetThresholdFailure, UpdateKeyFailure},
    ApiError
};

/// The reasons the account manager wasm reverts with, as `ApiError::User(code)`.
///
/// Each maps one failure of the execution engine's key management API, or one invalid argument,
/// to its own code, so a failed transaction says which step failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Error {
    /// The arguments ask for no change at all.
    EmptyChange = 1,
    /// A key in `set_keys` has weight 0; remove it with `remove_keys` instead.
    ZeroWeight = 2,
    /// A threshold of 0 was requested.
    ZeroThreshold = 3,
    /// A key is both in `set_keys` and in `remove_keys`, or twice in one of them.
    ConflictingKey = 4,
    /// Adding a key would exceed the maximum number of associated keys.
    MaxKeysLimit = 10,
    /// The signers' weight does not reach the `key_management` threshold (adding a key, or
    /// changing the weight of one in `set_keys`: the wasm tries to add it first).
    AddKeyPermissionDenied = 11,
    /// The key to update is not an associated key.
    UpdateMissingKey = 20,
    /// The signers' weight does not reach the `key_management` threshold (updating a key).
    UpdateKeyPermissionDenied = 21,
    /// Lowering the key's weight would take the total weight below a threshold.
    UpdateKeyThresholdViolation = 22,
    /// The key to remove is not an associated key.
    RemoveMissingKey = 30,
    /// The signers' weight does not reach the `key_management` threshold (removing a key).
    RemoveKeyPermissionDenied = 31,
    /// Removing the key would take the total weight below a threshold.
    RemoveKeyThresholdViolation = 32,
    /// The `key_management` threshold would be below the `deployment` threshold.
    KeyManagementBelowDeployment = 40,
    /// The `deployment` threshold would be above the `key_management` threshold.
    DeploymentAboveKeyManagement = 41,
    /// The signers' weight does not reach the `key_management` threshold (setting a threshold).
    SetThresholdPermissionDenied = 42,
    /// A threshold would be above the total weight of all associated keys.
    ThresholdAboveTotalWeight = 43,
    /// The execution engine reported a failure this version does not know.
    UnknownFailure = 99
}

impl Error {
    /// The code the wasm reverts with (`ApiError::User`).
    pub const fn code(self) -> u16 {
        self as u16
    }

    /// The error a reverted transaction's `ApiError::User(code)` stands for.
    pub fn from_code(code: u16) -> Option<Self> {
        ALL.iter().copied().find(|error| error.code() == code)
    }

    /// The error for a failed `add_associated_key`. The wasm never reports `DuplicateKey`: it
    /// updates the existing key instead.
    pub fn from_add_key_failure(failure: AddKeyFailure) -> Self {
        match failure {
            AddKeyFailure::MaxKeysLimit => Error::MaxKeysLimit,
            AddKeyFailure::DuplicateKey => Error::ConflictingKey,
            AddKeyFailure::PermissionDenied => Error::AddKeyPermissionDenied,
            _ => Error::UnknownFailure
        }
    }

    /// The error for a failed `update_associated_key`.
    pub fn from_update_key_failure(failure: UpdateKeyFailure) -> Self {
        match failure {
            UpdateKeyFailure::MissingKey => Error::UpdateMissingKey,
            UpdateKeyFailure::PermissionDenied => Error::UpdateKeyPermissionDenied,
            UpdateKeyFailure::ThresholdViolation => Error::UpdateKeyThresholdViolation,
            _ => Error::UnknownFailure
        }
    }

    /// The error for a failed `remove_associated_key`.
    pub fn from_remove_key_failure(failure: RemoveKeyFailure) -> Self {
        match failure {
            RemoveKeyFailure::MissingKey => Error::RemoveMissingKey,
            RemoveKeyFailure::PermissionDenied => Error::RemoveKeyPermissionDenied,
            RemoveKeyFailure::ThresholdViolation => Error::RemoveKeyThresholdViolation,
            _ => Error::UnknownFailure
        }
    }

    /// The error for a failed `set_action_threshold`.
    pub fn from_set_threshold_failure(failure: SetThresholdFailure) -> Self {
        match failure {
            SetThresholdFailure::KeyManagementThreshold => Error::KeyManagementBelowDeployment,
            SetThresholdFailure::DeploymentThreshold => Error::DeploymentAboveKeyManagement,
            SetThresholdFailure::PermissionDeniedError => Error::SetThresholdPermissionDenied,
            SetThresholdFailure::InsufficientTotalWeight => Error::ThresholdAboveTotalWeight,
            _ => Error::UnknownFailure
        }
    }

    /// A one-line description for a person reading a failed transaction.
    pub const fn description(self) -> &'static str {
        match self {
            Error::EmptyChange => "the arguments ask for no change",
            Error::ZeroWeight => "a key to set has weight 0; remove it instead",
            Error::ZeroThreshold => "a threshold of 0 was requested",
            Error::ConflictingKey => "a key is listed twice, or both set and removed",
            Error::MaxKeysLimit => "the account would have too many associated keys",
            Error::AddKeyPermissionDenied => {
                "adding or updating a key needs signers whose weight reaches key_management"
            }
            Error::UpdateMissingKey => "the key to update is not an associated key",
            Error::UpdateKeyPermissionDenied => {
                "updating a key needs signers whose weight reaches key_management"
            }
            Error::UpdateKeyThresholdViolation => {
                "lowering the weight would take the total below a threshold"
            }
            Error::RemoveMissingKey => "the key to remove is not an associated key",
            Error::RemoveKeyPermissionDenied => {
                "removing a key needs signers whose weight reaches key_management"
            }
            Error::RemoveKeyThresholdViolation => {
                "removing the key would take the total below a threshold"
            }
            Error::KeyManagementBelowDeployment => "key_management would be below deployment",
            Error::DeploymentAboveKeyManagement => "deployment would be above key_management",
            Error::SetThresholdPermissionDenied => {
                "setting a threshold needs signers whose weight reaches key_management"
            }
            Error::ThresholdAboveTotalWeight => {
                "a threshold would be above the total weight of all keys"
            }
            Error::UnknownFailure => "the execution engine reported an unknown failure"
        }
    }
}

const ALL: [Error; 17] = [
    Error::EmptyChange,
    Error::ZeroWeight,
    Error::ZeroThreshold,
    Error::ConflictingKey,
    Error::MaxKeysLimit,
    Error::AddKeyPermissionDenied,
    Error::UpdateMissingKey,
    Error::UpdateKeyPermissionDenied,
    Error::UpdateKeyThresholdViolation,
    Error::RemoveMissingKey,
    Error::RemoveKeyPermissionDenied,
    Error::RemoveKeyThresholdViolation,
    Error::KeyManagementBelowDeployment,
    Error::DeploymentAboveKeyManagement,
    Error::SetThresholdPermissionDenied,
    Error::ThresholdAboveTotalWeight,
    Error::UnknownFailure
];

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        ApiError::User(error.code())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_round_trip() {
        for (i, error) in ALL.iter().enumerate() {
            assert_eq!(Error::from_code(error.code()), Some(*error));
            for other in &ALL[i + 1..] {
                assert_ne!(error.code(), other.code());
            }
        }
        assert_eq!(Error::from_code(0), None);
    }

    /// The codes are compiled into the committed account_manager.wasm and read back by tools
    /// from failed transactions, so they are written out here.
    #[test]
    fn codes_are_the_published_ones() {
        let expected: [(Error, u16); 17] = [
            (Error::EmptyChange, 1),
            (Error::ZeroWeight, 2),
            (Error::ZeroThreshold, 3),
            (Error::ConflictingKey, 4),
            (Error::MaxKeysLimit, 10),
            (Error::AddKeyPermissionDenied, 11),
            (Error::UpdateMissingKey, 20),
            (Error::UpdateKeyPermissionDenied, 21),
            (Error::UpdateKeyThresholdViolation, 22),
            (Error::RemoveMissingKey, 30),
            (Error::RemoveKeyPermissionDenied, 31),
            (Error::RemoveKeyThresholdViolation, 32),
            (Error::KeyManagementBelowDeployment, 40),
            (Error::DeploymentAboveKeyManagement, 41),
            (Error::SetThresholdPermissionDenied, 42),
            (Error::ThresholdAboveTotalWeight, 43),
            (Error::UnknownFailure, 99)
        ];
        for (error, code) in expected {
            assert_eq!(error.code(), code, "{error:?}");
            assert_eq!(Error::from_code(code), Some(error));
            assert_eq!(ApiError::from(error), ApiError::User(code));
        }
    }

    #[test]
    fn engine_failures_map_to_their_own_errors() {
        assert_eq!(
            Error::from_add_key_failure(AddKeyFailure::MaxKeysLimit),
            Error::MaxKeysLimit
        );
        assert_eq!(
            Error::from_add_key_failure(AddKeyFailure::DuplicateKey),
            Error::ConflictingKey
        );
        assert_eq!(
            Error::from_add_key_failure(AddKeyFailure::PermissionDenied),
            Error::AddKeyPermissionDenied
        );
        assert_eq!(
            Error::from_update_key_failure(UpdateKeyFailure::MissingKey),
            Error::UpdateMissingKey
        );
        assert_eq!(
            Error::from_update_key_failure(UpdateKeyFailure::PermissionDenied),
            Error::UpdateKeyPermissionDenied
        );
        assert_eq!(
            Error::from_update_key_failure(UpdateKeyFailure::ThresholdViolation),
            Error::UpdateKeyThresholdViolation
        );
        assert_eq!(
            Error::from_remove_key_failure(RemoveKeyFailure::MissingKey),
            Error::RemoveMissingKey
        );
        assert_eq!(
            Error::from_remove_key_failure(RemoveKeyFailure::PermissionDenied),
            Error::RemoveKeyPermissionDenied
        );
        assert_eq!(
            Error::from_remove_key_failure(RemoveKeyFailure::ThresholdViolation),
            Error::RemoveKeyThresholdViolation
        );
        assert_eq!(
            Error::from_set_threshold_failure(SetThresholdFailure::KeyManagementThreshold),
            Error::KeyManagementBelowDeployment
        );
        assert_eq!(
            Error::from_set_threshold_failure(SetThresholdFailure::DeploymentThreshold),
            Error::DeploymentAboveKeyManagement
        );
        assert_eq!(
            Error::from_set_threshold_failure(SetThresholdFailure::PermissionDeniedError),
            Error::SetThresholdPermissionDenied
        );
        assert_eq!(
            Error::from_set_threshold_failure(SetThresholdFailure::InsufficientTotalWeight),
            Error::ThresholdAboveTotalWeight
        );
    }

    #[test]
    fn every_error_has_its_own_description() {
        for (i, error) in ALL.iter().enumerate() {
            assert!(!error.description().is_empty(), "{error:?}");
            for other in &ALL[i + 1..] {
                assert_ne!(
                    error.description(),
                    other.description(),
                    "{error:?} {other:?}"
                );
            }
        }
    }
}
