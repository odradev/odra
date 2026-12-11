### Fixed
- `#[cfg(..)]` on a field of a module applies to everything `#[odra::module]` generates for it: its instance
  in `Module::new`, its storage layout entry, and the events, errors and schema custom types read from its
  type. Only the struct had it, so with the cfg off the module did not compile. A field behind a cfg keeps its
  storage index, so the fields after it keep theirs with the cfg on or off (#763).
