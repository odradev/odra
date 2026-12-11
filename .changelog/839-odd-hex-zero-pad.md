### Fixed
- `odra-cli` and `odra-storage-reader` (the `odra-schema` codec) read hex with an odd number of digits with a
  leading zero, as they already did for a `u8`: a byte array given as `0x1` is `0x01` repeated, `0xabc` is
  `0x0abc`. The digits used to be written twice, so `0x1` was `0x11` and `0xabc` was `0xabcabc`. An argument or a
  storage key written that way now gives other bytes (#839).
