### Fixed
- `odra-wasm-client-builder`: `generate_wasm_client_code` returns the new `Error::CommandFailed` when `cargo fmt`
  or `wasm-pack build` exits with an error. It only checked that the command started, so a client whose generated
  code did not compile still returned `Ok`, and `cargo odra generate-client` reported success without a built
  `pkg-web`. Such a build now fails, and so does one where `cargo fmt` fails (e.g. `rustfmt` is not installed)
  (#798).
