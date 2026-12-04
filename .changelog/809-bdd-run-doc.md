### Fixed
- `odra_bdd::run`: the doc said it exits the process. It panics with a summary when a step failed or has no
  definition, or a feature file could not be parsed, and returns otherwise, so code after `run(...)` runs only
  when every scenario passed (#809).
