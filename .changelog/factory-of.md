### Added
- `#[odra::module(factory_of = Child)]`: a factory with its own logic. The factory is an ordinary module
  (its own `init`, `upgrade`, fields, submodules such as `Ownable`, any entry points) that deploys and
  upgrades children of one type with a `Children<Child>` field. The child says
  `#[odra::module(factory = Factory)]` (on the struct and the impl block, like `factory = on`): its
  exports but `init` and `upgrade` go into the factory's wasm, and the factory's `init` / `upgrade`
  exports run the child's when `Children` installs or upgrades a child. A factory without its own
  `init` or `upgrade` gets ones that serve only its children. The child can still be deployed on its
  own. Migration is two steps: upgrade the factory to the new wasm, then call a factory entry point that
  runs `Children::upgrade`. Example: `examples/src/factory/children.rs`.
- `odra::factory::FactoryOf` and `ChildOf<F>`, implemented by the macros: the compiler checks that the
  factory and the child name each other, so a misspelled `factory = ..` or a factory without
  `factory_of` fails the build.
- A `factory_of` module may have an entry point named `new_contract` (reserved in every other module), so
  a factory with its own logic can replace a factory generated with `factory = on` in place and keep the
  `new_contract` its callers use (e.g. a hub contract that calls it through the generated
  `ContractRef`). `upgrade_child_contract` and `batch_upgrade_child_contract` stay reserved.

### Changed
- `#[odra::module(factory = <value>)]` takes the ident of a factory besides `on` and `off`; the error
  "is not a `factory` value" is gone, an unknown ident is an unknown type. `factory = SomeFactory`
  together with `factory_of` or `factory = on` together with `factory_of` is an error.
- A factory and its child with an entry point of the same name (other than `init` and `upgrade`) fail
  to compile, with an error that names the entry point, instead of a duplicate wasm export.
