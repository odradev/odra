### Changed
- Templates and the workspace: `rust-toolchain.toml` also lists the `rust-src` component and the
  `wasm32-unknown-unknown` target, so rustup installs them with the pinned nightly on the first build. The
  manual `rustup target add wasm32-unknown-unknown` step is gone from the templates' README. rust-analyzer from
  the pinned toolchain (the `rust-analyzer` component, already listed) needs `rust-src` to load the standard
  library; without it, or with the newer rust-analyzer bundled with the VS Code extension, standard macros
  such as `vec!` and `panic!` do not resolve.
