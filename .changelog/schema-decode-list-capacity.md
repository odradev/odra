### Fixed
- `odra-schema` codec: decoding a list or map whose length prefix is larger than the bytes left is an
  error. `decode` reserved memory for the declared length before reading any item, so a list of
  `u32::MAX` items in a few bytes aborted the process on a failed allocation, and a list or map of `()`
  items looped over the declared length.
