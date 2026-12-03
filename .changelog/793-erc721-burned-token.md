### Fixed
- `Erc721Base::exists` is false for a burned token. `Erc721Token::burn` leaves `owners[id]` set to `None`, and
  `exists` only checked that the entry was there, so a burned id still existed: `get_approved` returned
  `Ok(None)` instead of reverting with `InvalidTokenId`, and minting the id again reverted with
  `TokenAlreadyExists`. A burned id now behaves like one never minted, as in OpenZeppelin and `Cep95`: every call
  on it reverts with `InvalidTokenId` and it can be minted again. In a deployed contract that is upgraded, ids
  burned before the upgrade become mintable again (#793).
