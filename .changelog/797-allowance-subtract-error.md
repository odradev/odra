### Fixed
- `Cep18AllowancesStorage::subtract` reverts with `ExecutionError::SubtractionOverflow` when the allowance would go
  below zero, like the balance and total supply storages. It reported `AdditionOverflow` (#797).
