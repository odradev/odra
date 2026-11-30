### Fixed
- `odra-cli` and `odra-storage-reader` (the `odra-schema` codec) check the length of a byte array given as hex
  items: `0x0102,0x03,0x04,0x05` for a `[u8; 4]` is four items but five bytes, and is now rejected with
  `Format::InvalidLength`. It used to give the five bytes, which the contract then rejected or misread (#841).
