### Fixed
- `odra-cli` and `odra-storage-reader` (the `odra-schema` codec) write a map given as text (`2=5,1=6`) as
  `BTreeMap::to_bytes` does: sorted by the keys' order (`Ord`, not their bytes, so `256` comes after `2` and `"aa"`
  before `"b"`), each key once. The entries were written in the order they were typed. A contract reads the same
  map either way, but a `Mapping` key that is a map hashed to another storage key than the contract's, so the
  lookup missed. Changed behaviour: a key written twice (`1=5,1=6`, also `1` and `0x01`) is
  `Error::InvalidMap`; it used to be sent twice and the contract kept the last value (#840).
