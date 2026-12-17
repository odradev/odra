### Added
- `odra-cli`: global flags `--livenet-env <NAME>` and `--secret-key <FILE>`. `--livenet-env nctl` reads the livenet
  settings from `nctl.env` (then `.env`), as `ODRA_CASPER_LIVENET_ENV=nctl` does, and is an error when that file
  does not exist; `--secret-key` signs with another key than `ODRA_CASPER_LIVENET_SECRET_KEY_PATH`, e.g. a second
  account. Both win over the variables and the `.env` files, so a call as another account on a local network is
  `cargo run --bin <project>_cli -- --livenet-env nctl --secret-key .node-keys/secret_key_1.pem contract ...`,
  a command without a variable in front of it (#947).
