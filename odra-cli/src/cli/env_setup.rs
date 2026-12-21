//! Interactive setup for the livenet host environment.
//!
//! The livenet `HostEnv` needs four `ODRA_CASPER_LIVENET_*` settings: the node RPC address, the
//! chain name, the events URL and the secret-key path. Previously a single missing value aborted
//! the whole CLI before the user could do anything about it. Instead we prompt for the missing (or
//! unloadable) value at runtime, set it in the process environment and retry — so a fresh checkout
//! can be configured without first hand-editing a `.env` file.
//!
//! Prompting only makes sense with a human at the keyboard. On a non-interactive stdin (CI, pipes)
//! we keep the original fail-fast behaviour: print what is missing and exit non-zero.
//!
//! Once the configuration is complete we offer to persist the values the user just typed to a
//! `.env` file in the current directory, so the next run starts without any prompting.

use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use odra::host::HostEnv;
use odra_casper_livenet_env::{LivenetError, SigningTransportConfig, ENV_SIGNING_TRANSPORT};

const ENV_NODE_ADDRESS: &str = "ODRA_CASPER_LIVENET_NODE_ADDRESS";
const ENV_CHAIN_NAME: &str = "ODRA_CASPER_LIVENET_CHAIN_NAME";
const ENV_EVENTS_URL: &str = "ODRA_CASPER_LIVENET_EVENTS_URL";
const ENV_SECRET_KEY_PATH: &str = "ODRA_CASPER_LIVENET_SECRET_KEY_PATH";
const ENV_STATE_ROOT_HASH: &str = "ODRA_CASPER_LIVENET_STATE_ROOT_HASH";
const ENV_LIVENET_ENV: &str = "ODRA_CASPER_LIVENET_ENV";

const DOCS_URL: &str = "https://odra.dev/docs/backends/livenet#setup";

/// Builds the livenet host environment, prompting for any missing configuration on a TTY.
///
/// Loops over [`env_safe`](odra_casper_livenet_env::env_safe): on a fixable configuration error it
/// asks for the offending value, sets it in the environment and tries again. Values are validated
/// the same way as on startup, so a wrong secret-key path simply re-prompts. Anything that can't be
/// fixed by a prompt — or an empty answer / missing TTY — exits the process.
pub(super) fn create_host_env() -> HostEnv {
    let mut intro_shown = false;
    // Values the user typed this run, kept in entry order so we can offer to save them.
    let mut entered: Vec<(String, String)> = Vec::new();
    loop {
        let err = match odra_casper_livenet_env::env_safe() {
            Ok(env) => {
                offer_to_save(&entered);
                return env;
            }
            Err(err) => err
        };

        // Work out which variable to (re)ask for; bail on anything a prompt can't fix.
        let var = match &err {
            LivenetError::EnvVariableNotSet(var) => var.clone(),
            LivenetError::SecrectKeyLoadError(_) => ENV_SECRET_KEY_PATH.to_string(),
            other => fail(&format!("Livenet misconfigured: {other:#}"))
        };

        // Without a TTY there is nobody to prompt — keep the fail-fast behaviour.
        if !io::stdin().is_terminal() {
            report_problem(&err);
            fail("No interactive terminal to prompt on. Set the variable(s) above and re-run.");
        }

        if !intro_shown {
            prettycli::warn("Livenet configuration is incomplete.");
            prettycli::info("Enter the values below to continue (empty input or Ctrl-D aborts).");
            prettycli::link(DOCS_URL);
            intro_shown = true;
        }

        // Explain a bad secret key before re-asking for its path.
        if let LivenetError::SecrectKeyLoadError(e) = &err {
            prettycli::error(&format!("Could not load the secret key: {e}"));
        }

        let (label, hint) = describe(&var);
        prettycli::info(&format!("{label}  (${var})"));
        if !hint.is_empty() {
            prettycli::info(&format!("  {hint}"));
        }

        match prompt() {
            Some(value) => {
                std::env::set_var(&var, &value);
                // Re-asking for the same variable (e.g. a bad key path) overwrites the old answer.
                match entered.iter_mut().find(|(v, _)| v == &var) {
                    Some(slot) => slot.1 = value,
                    None => entered.push((var, value))
                }
            }
            None => fail("Aborted: livenet configuration was not provided.")
        }
    }
}

/// Builds the livenet host environment without prompting, returning the configuration problem as
/// a message instead of exiting. Used where a missing configuration is something to report, not to
/// fix (e.g. `config`).
pub(super) fn try_create_host_env() -> Result<HostEnv, String> {
    odra_casper_livenet_env::env_safe().map_err(|err| problem_message(&err))
}

/// Reads a single trimmed line from stdin. Returns `None` on EOF, error or empty input.
fn prompt() -> Option<String> {
    print!("  > ");
    if io::stdout().flush().is_err() {
        return None;
    }
    let mut input = String::new();
    match io::stdin().read_line(&mut input) {
        Ok(0) | Err(_) => None,
        Ok(_) => {
            let value = input.trim().to_string();
            (!value.is_empty()).then_some(value)
        }
    }
}

/// Human-readable label and an example/hint for a known configuration variable.
fn describe(var: &str) -> (&'static str, &'static str) {
    match var {
        ENV_NODE_ADDRESS => ("Node RPC address", "e.g. http://localhost:11101"),
        ENV_CHAIN_NAME => ("Chain name", "e.g. casper-net-1"),
        ENV_EVENTS_URL => ("Events URL", "e.g. http://localhost:18101/events"),
        ENV_SECRET_KEY_PATH => ("Secret key path", "path to a PEM-encoded secret key"),
        _ => ("Configuration value", "")
    }
}

/// Prints the configuration problem and a link to the docs (used on the non-interactive path).
fn report_problem(err: &LivenetError) {
    prettycli::error(&problem_message(err));
    prettycli::info("Visit the official docs to read more:");
    prettycli::link(DOCS_URL);
}

/// One-line description of a livenet configuration problem.
fn problem_message(err: &LivenetError) -> String {
    match err {
        LivenetError::EnvVariableNotSet(var) => {
            format!("Livenet env misconfigured! {var} env var is missing.")
        }
        LivenetError::SecrectKeyLoadError(e) => {
            format!("Could not load the livenet secret key: {e}")
        }
        other => format!("Livenet misconfigured: {other:#}")
    }
}

/// Offers to persist the interactively-entered values to a `.env` file in the current directory.
///
/// Does nothing when nothing was entered (config was already complete) or the user declines.
fn offer_to_save(entered: &[(String, String)]) {
    if entered.is_empty() {
        return;
    }

    let path = match env_file_path() {
        Some(path) => path,
        None => return
    };

    let question = if path.exists() {
        format!(
            "Save this configuration to {}? (existing values are updated)",
            path.display()
        )
    } else {
        format!(
            "Save this configuration to {} for next time?",
            path.display()
        )
    };
    if !confirm(&question) {
        return;
    }

    match write_env_file(&path, entered) {
        Ok(()) => prettycli::info(&format!("Saved configuration to {}", path.display())),
        Err(e) => prettycli::warn(&format!("Could not write {}: {e}", path.display()))
    }
}

/// Path to the `.env` file in the current working directory, if it can be resolved.
fn env_file_path() -> Option<PathBuf> {
    std::env::current_dir().ok().map(|dir| dir.join(".env"))
}

/// Writes the entries to `path`, replacing any existing `VAR=...` line in place and appending the
/// rest. Other lines (comments, unrelated variables) are preserved verbatim.
fn write_env_file(path: &Path, entries: &[(String, String)]) -> io::Result<()> {
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();

    for (var, value) in entries {
        let prefix = format!("{var}=");
        let new_line = format!("{var}={value}");
        match lines
            .iter_mut()
            .find(|l| l.trim_start().starts_with(&prefix))
        {
            Some(slot) => *slot = new_line,
            None => lines.push(new_line)
        }
    }

    let mut content = lines.join("\n");
    content.push('\n');
    std::fs::write(path, content)
}

/// Asks a yes/no question on the TTY. Defaults to `no` on empty input, EOF or error.
fn confirm(question: &str) -> bool {
    prettycli::info(question);
    print!("  [y/N] > ");
    if io::stdout().flush().is_err() {
        return false;
    }
    let mut input = String::new();
    match io::stdin().read_line(&mut input) {
        Ok(0) | Err(_) => false,
        Ok(_) => matches!(input.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    }
}

/// Prints an error and exits the process with a non-zero status.
fn fail(msg: &str) -> ! {
    prettycli::error(msg);
    std::process::exit(1);
}

/// Applies `--livenet-env <NAME>` and `--secret-key <FILE>` before the `.env` files are read:
/// they set `ODRA_CASPER_LIVENET_ENV` and `ODRA_CASPER_LIVENET_SECRET_KEY_PATH` for this process,
/// so the flags win over the variables and over the files (which never replace a variable that is
/// set). A `--livenet-env` whose file does not exist is an error rather than silently nothing.
/// Like `--state-root-hash`, they are read from the raw process arguments, once per process.
pub(super) fn apply_env_and_key_args(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let (env_name, key) = env_and_key_values(args, |file| file.is_file())?;
    if let Some(name) = env_name {
        std::env::set_var(ENV_LIVENET_ENV, name);
    }
    if let Some(key) = key {
        std::env::set_var(ENV_SECRET_KEY_PATH, key);
    }
    Ok(())
}

/// The values `--livenet-env` and `--secret-key` give, if any; an error when the `.env` file
/// `--livenet-env` names does not exist (`file_exists` checks it, relative to the working directory).
fn env_and_key_values(
    args: impl IntoIterator<Item = String>,
    file_exists: impl Fn(&Path) -> bool
) -> Result<(Option<String>, Option<String>), String> {
    let args: Vec<String> = args.into_iter().collect();
    let env_name = flag_value(crate::cmd::args::ARG_LIVENET_ENV, args.iter().cloned());
    if let Some(name) = &env_name {
        let file = PathBuf::from(name).with_extension("env");
        if !file_exists(&file) {
            let dir = std::env::current_dir()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default();
            return Err(format!(
                "--livenet-env {name}: there is no {} in {dir}",
                file.display()
            ));
        }
    }
    let key = flag_value(crate::cmd::args::ARG_SECRET_KEY, args);
    Ok((env_name, key))
}

/// Honours a global `--state-root-hash <HEX>` before the host environment exists.
///
/// The environment is created once per process (the REPL keeps it for the whole session), so the
/// flag is picked out of the raw process arguments and handed to the livenet backend through its
/// environment variable.
pub(super) fn apply_state_root_hash_arg(args: impl IntoIterator<Item = String>) {
    if let Some(hash) = state_root_hash_arg(args) {
        std::env::set_var(ENV_STATE_ROOT_HASH, hash);
    }
}

fn state_root_hash_arg(args: impl IntoIterator<Item = String>) -> Option<String> {
    flag_value(crate::cmd::args::ARG_STATE_ROOT_HASH, args)
}

/// Chooses where a transaction of a multisig account waits for the other signatures before the
/// host environment exists: `--offline <DIR>` writes it to a file in `DIR`; otherwise
/// `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT` from the environment or a `.env` file counts; when it
/// is not set, CSPR.cloud on the chains it serves (`casper-test`, `casper`) and none elsewhere
/// (see [SigningTransportConfig::default_for_chain]). It only matters for an account whose loaded
/// keys do not reach its `deployment` threshold.
pub(super) fn apply_signing_transport_arg(args: impl IntoIterator<Item = String>) {
    // The `.env` files first, so a transport set there is not overridden by the default.
    odra_casper_livenet_env::load_env_files();
    let current = std::env::var(ENV_SIGNING_TRANSPORT).ok();
    let offline = flag_value(crate::cmd::args::ARG_OFFLINE, args).map(|dir| {
        let dir = PathBuf::from(dir);
        match std::env::current_dir() {
            Ok(cwd) if dir.is_relative() => cwd.join(dir),
            _ => dir
        }
    });
    let chain = std::env::var(ENV_CHAIN_NAME).ok();
    if let Some(value) = signing_transport_value(offline, current, chain.as_deref()) {
        std::env::set_var(ENV_SIGNING_TRANSPORT, value);
    }
}

/// The value `ODRA_CASPER_LIVENET_SIGNING_TRANSPORT` gets: `offline:<dir>` with `--offline`,
/// the default of `chain` when it is not set; `None` keeps the value it has.
fn signing_transport_value(
    offline: Option<PathBuf>,
    current: Option<String>,
    chain: Option<&str>
) -> Option<String> {
    let default = || SigningTransportConfig::default_for_chain(chain).to_env_value();
    match (offline, current) {
        (Some(dir), _) => Some(SigningTransportConfig::Offline(dir).to_env_value()),
        (None, None) => Some(default()),
        (None, Some(value)) if value.trim().is_empty() => Some(default()),
        (None, Some(_)) => None
    }
}

/// The value of the global flag `--<name>`, as `--<name> <value>` or `--<name>=<value>`.
fn flag_value(name: &str, args: impl IntoIterator<Item = String>) -> Option<String> {
    let flag = format!("--{name}");
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == flag {
            return args.next();
        }
        if let Some(value) = arg.strip_prefix(&format!("{flag}=")) {
            return Some(value.to_string());
        }
    }
    None
}

#[cfg(test)]
mod signing_transport_tests {
    use super::{flag_value, signing_transport_value};
    use std::path::PathBuf;

    #[test]
    fn offline_wins_then_the_configured_transport_then_the_chains_default() {
        let dir = PathBuf::from("/tmp/signatures");
        let testnet = Some("casper-test");
        assert_eq!(
            signing_transport_value(Some(dir.clone()), Some("cspr-cloud".to_string()), testnet),
            Some("offline:/tmp/signatures".to_string())
        );
        assert_eq!(
            signing_transport_value(None, Some("offline:/elsewhere".to_string()), testnet),
            None
        );
        assert_eq!(
            signing_transport_value(None, None, testnet),
            Some("cspr-cloud".to_string())
        );
        assert_eq!(
            signing_transport_value(None, Some(" ".to_string()), Some("casper")),
            Some("cspr-cloud".to_string())
        );
    }

    #[test]
    fn off_the_chains_cspr_cloud_serves_the_default_is_none() {
        // NCTL: CSPR.cloud can never work there.
        assert_eq!(
            signing_transport_value(None, None, Some("casper-net-1")),
            Some("none".to_string())
        );
        // A transport set explicitly is kept, even a wrong one: `config` warns about it.
        assert_eq!(
            signing_transport_value(None, Some("cspr-cloud".to_string()), Some("casper-net-1")),
            None
        );
        // The chain is not known yet (it may still be asked for): as before.
        assert_eq!(
            signing_transport_value(None, None, None),
            Some("cspr-cloud".to_string())
        );
    }

    #[test]
    fn reads_the_offline_flag_in_both_forms() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            flag_value("offline", args(&["cli", "--offline", "sigs", "transfer"])),
            Some("sigs".to_string())
        );
        assert_eq!(
            flag_value("offline", args(&["cli", "transfer", "--offline=sigs"])),
            Some("sigs".to_string())
        );
        assert_eq!(flag_value("offline", args(&["cli", "transfer"])), None);
    }
}

#[cfg(test)]
mod state_root_hash_arg_tests {
    use super::state_root_hash_arg;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn finds_the_flag_in_both_forms() {
        assert_eq!(
            state_root_hash_arg(args(&["cli", "--state-root-hash", "abcd", "status"])),
            Some("abcd".to_string())
        );
        assert_eq!(
            state_root_hash_arg(args(&["cli", "status", "--state-root-hash=abcd"])),
            Some("abcd".to_string())
        );
        assert_eq!(state_root_hash_arg(args(&["cli", "status"])), None);
        assert_eq!(
            state_root_hash_arg(args(&["cli", "--state-root-hash"])),
            None
        );
    }
}

#[cfg(test)]
mod env_and_key_args_tests {
    use super::env_and_key_values;
    use std::path::Path;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn reads_both_flags_in_both_forms() {
        let exists = |file: &Path| file == Path::new("nctl.env");
        assert_eq!(
            env_and_key_values(
                args(&[
                    "cli",
                    "--livenet-env",
                    "nctl",
                    "contract",
                    "Shop",
                    "buy",
                    "--secret-key=.node-keys/secret_key_1.pem"
                ]),
                exists
            ),
            Ok((
                Some("nctl".to_string()),
                Some(".node-keys/secret_key_1.pem".to_string())
            ))
        );
        assert_eq!(
            env_and_key_values(args(&["cli", "--livenet-env=nctl.env", "whoami"]), exists),
            Ok((Some("nctl.env".to_string()), None))
        );
        assert_eq!(
            env_and_key_values(args(&["cli", "whoami"]), exists),
            Ok((None, None))
        );
    }

    #[test]
    fn a_missing_env_file_is_an_error() {
        let result =
            env_and_key_values(args(&["cli", "--livenet-env", "nctl", "whoami"]), |_| false);
        let err = result.unwrap_err();
        assert!(
            err.starts_with("--livenet-env nctl: there is no nctl.env in "),
            "{err}"
        );
    }
}
