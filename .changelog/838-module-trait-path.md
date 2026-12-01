### Fixed
- `#[odra::module]` on a struct compiles without the `Module` trait in scope: the generated `impl` names
  `odra::module::Module` by its full path, as the rest of the generated code names the prelude's items since #403.
  A crate without `use odra::prelude::*` failed with ``cannot find trait `Module` in this scope`` on every module
  struct, and so on every `odra::named_keys` macro (#838).
