### Changed
- **Can break a build:** `odra-cli`: a `U512` argument of an entry point, a constructor or a scenario (also a
  struct field, a list element or `some:<value>`) is an amount of CSPR (#926): `--amount 20`, `--amount 2.5` and
  `--amount 2.5cspr` are CSPR, `--amount 20000motes` is motes. A plain number used to be motes, so a script that
  passes motes without the `motes` suffix now sends a billion times more. The help and `inspect` show the type as
  `CSPR|<N>motes`. `--gas` and `--attached_value` are unchanged (a plain number is motes, `X.Y cspr` is CSPR).
