### Fixed
- `ContractEnv::verify_signature` rejects a signature with bytes after it. It read the signature with
  `Signature::from_bytes` and dropped the remainder, so a valid signature with any bytes appended still verified
  and returned `true`. The signature now has to be exactly one serialized `Signature` (the tag byte and the
  signature bytes); anything left over reverts with `CouldNotDeserializeSignature`, like a signature that is too
  short or has an unknown tag. This also applies to `Cep2612::permit` and the `Cep3009` authorizations, which call
  it. A caller that passed a signature with extra bytes after it, and relied on it verifying, now gets the revert
  and has to pass the signature alone.
