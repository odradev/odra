### Changed
- `odra-cli`: every amount takes the same notation (#926). A plain whole number is taken as it is (motes for a CSPR
  amount), and `X.Y cspr` (`20cspr`, `2.5 cspr`, any case) is CSPR converted to motes. This now holds for arguments of
  every unsigned integer type from `U32` up (`U32`, `U64`, `U128`, `U256`, `U512`, also struct fields, list elements
  and `some:<value>`), not only for `--gas` and `--attached_value`, so `--amount 20cspr` works for a `U512` or a
  `U256` argument. The help and `inspect` show such a type as e.g. `DECIMAL|<X.Y>cspr`. A decimal without the suffix
  (`--gas 2.5`), which `--gas` and `--attached_value` used to read as CSPR, is refused with a hint to add `cspr`;
  a whole number of motes in `--attached_value` may now exceed `u64`.
