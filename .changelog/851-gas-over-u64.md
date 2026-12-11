### Fixed
- `odra-cli`: `--gas` above `u64::MAX` motes (e.g. `20000000000 cspr`) is rejected with a validation error,
  "Gas must be at most 18446744073.709551615 CSPR", instead of panicking (#851).
