### Fixed
- `#[cfg(..)]` on a named field of an `#[odra::odra_type]` struct or enum variant applies to everything the macro
  generates for it: `FromBytes`, `ToBytes` (with `serialized_length`) and the schema (its member and the custom
  types of its type). Only the type had it, so with the cfg off the type did not compile. With the cfg on the
  bytes are the same as before; with it off the field takes no bytes, so the same type has a different wire
  format in builds with different cfgs (features): a contract and its clients must agree on them (#764).

### Changed
- **Can break a build**: `#[cfg(..)]` on a field of a tuple variant of an `#[odra::odra_type]` enum
  (`Circle(#[cfg(..)] u32)`) is rejected with a message: its fields are read and written by position. Before, it
  compiled only with the cfg on. Give the variant named fields to put one behind a cfg (#764).
