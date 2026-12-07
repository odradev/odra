### Fixed
- `odra-storage-reader`: `decode` returns a `Decode` error ("N bytes left after the value", with the raw bytes)
  when the value does not use all the stored bytes. It returned the value and dropped the rest, so a field read
  with the wrong type (an outdated schema file, say) showed a plausible value instead of an error: a `U8` with
  the bytes `0203` read as `2`. Values that decoded with bytes left over now fail; `decodeRaw` is unchanged
  (#780).
