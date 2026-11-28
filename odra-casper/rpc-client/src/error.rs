use odra_core::prelude::Address;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LivenetError {
    #[error("Livenet communication error")]
    RpcCommunicationFailure,
    #[error("RPC request error {0}: {1}")]
    RpcRequestError(String, String),
    #[error("Livenet execution error {0}")]
    ExecutionError(String),
    #[error("Serialization error")]
    SerializationError,
    #[error("Couldn't get block time")]
    BlockTimeError,
    #[error("Casper client error: {0}")]
    ClientError(String),
    #[error("Couldn't query dictionary")]
    DictQueryError,
    #[error("Gas not set")]
    GasNotSet,
    #[error("Invalid target address for transfer: {0:?}")]
    InvalidTransferTarget(Address),
    #[error("Invalid transaction")]
    InvalidTransaction,
    #[error("Environment variable {0} must be set. Have you setup your .env file?")]
    EnvVariableNotSet(String),
    #[error(transparent)]
    SecrectKeyLoadError(#[from] odra_core::casper_types::crypto::ErrorExt)
}

impl LivenetError {
    pub fn error_message(&self) -> String {
        match self {
            LivenetError::RpcCommunicationFailure => "Livenet communication error".to_string(),
            LivenetError::ExecutionError(error_message) => error_message.to_string(),
            _ => self.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execution_error_message_is_the_bare_node_message() {
        let error = LivenetError::ExecutionError("User error: 1".to_string());
        assert_eq!(error.error_message(), "User error: 1");
        assert_eq!(error.to_string(), "Livenet execution error User error: 1");
    }

    #[test]
    fn other_error_messages_are_their_display() {
        assert_eq!(
            LivenetError::RpcCommunicationFailure.error_message(),
            "Livenet communication error"
        );
        assert_eq!(LivenetError::GasNotSet.error_message(), "Gas not set");
        assert_eq!(
            LivenetError::EnvVariableNotSet("ODRA_X".to_string()).error_message(),
            "Environment variable ODRA_X must be set. Have you setup your .env file?"
        );
    }
}
