use crate::prelude::*;

/// A trait that allows safe unwrapping in the context of a smart contract.
///
/// On failure the contract does not panic, but reverts calling [`ContractEnv::revert`](crate::ContractEnv::revert()).
/// Works with `Result` and `Option`.
pub trait UnwrapOrRevert<T> {
    /// On success, unwraps the value into its inner type,
    /// on failure, calls [`ContractEnv::revert`](crate::ContractEnv::revert()) with the passed error.
    fn unwrap_or_revert_with<E: Into<OdraError>, M: Revertible>(self, rev: &M, err: E) -> T;
    /// On success, unwraps the value into its inner type,
    /// on failure, calls [`ContractEnv::revert`](crate::ContractEnv::revert()) with the default error.
    fn unwrap_or_revert<M: Revertible>(self, rev: &M) -> T;
}

impl<T, E: Into<OdraError>> UnwrapOrRevert<T> for Result<T, E> {
    fn unwrap_or_revert_with<F: Into<OdraError>, M: Revertible>(self, rev: &M, err: F) -> T {
        self.unwrap_or_else(|_| rev.revert(err))
    }

    fn unwrap_or_revert<M: Revertible>(self, rev: &M) -> T {
        self.unwrap_or_else(|err| rev.revert(err))
    }
}

impl<T> UnwrapOrRevert<T> for Option<T> {
    fn unwrap_or_revert_with<E: Into<OdraError>, M: Revertible>(self, rev: &M, err: E) -> T {
        self.unwrap_or_else(|| rev.revert(err))
    }

    fn unwrap_or_revert<M: Revertible>(self, rev: &M) -> T {
        self.unwrap_or_else(|| rev.revert(ExecutionError::UnwrapError))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_context::memory_env;

    #[test]
    #[should_panic(expected = "ZeroAddress")]
    fn an_error_reverts_with_the_error_given() {
        let (env, _) = memory_env();
        let result: Result<u32, ExecutionError> = Err(ExecutionError::UnwrapError);
        result.unwrap_or_revert_with(&env, ExecutionError::ZeroAddress);
    }

    #[test]
    #[should_panic(expected = "MissingArg")]
    fn an_error_reverts_with_itself() {
        let (env, _) = memory_env();
        let result: Result<u32, ExecutionError> = Err(ExecutionError::MissingArg);
        result.unwrap_or_revert(&env);
    }

    #[test]
    #[should_panic(expected = "UnwrapError")]
    fn none_reverts_with_unwrap_error() {
        let (env, _) = memory_env();
        None::<u32>.unwrap_or_revert(&env);
    }

    #[test]
    fn a_value_is_returned() {
        let (env, _) = memory_env();
        assert_eq!(Some(1).unwrap_or_revert(&env), 1);
        assert_eq!(Ok::<u32, ExecutionError>(2).unwrap_or_revert(&env), 2);
        assert_eq!(
            Some(3).unwrap_or_revert_with(&env, ExecutionError::ZeroAddress),
            3
        );
    }
}
