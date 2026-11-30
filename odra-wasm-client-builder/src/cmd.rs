use quote::ToTokens;
use std::{
    fs::File,
    io::Write,
    path::Path,
    process::{Command, ExitStatus}
};

use crate::error::{Error, Result};

pub fn fmt<P: AsRef<Path>>(path: &P) -> Result<()> {
    let status = Command::new("cargo")
        .arg("fmt")
        .current_dir(path)
        .status()?;
    check("cargo fmt", status)
}

pub fn build<P: AsRef<Path>>(path: &P) -> Result<()> {
    let status = Command::new("wasm-pack")
        .arg("build")
        .arg("--target")
        .arg("web")
        .arg("--out-dir")
        .arg("pkg-web")
        .arg("--release")
        .arg(path.as_ref().to_str().ok_or(Error::InvalidSchemaPath)?)
        .status()?;
    check("wasm-pack build", status)
}

pub fn write<P: AsRef<Path>, C: ToTokens>(path: &P, code: C) -> Result<()> {
    let path = path.as_ref().join("src/lib.rs");
    let mut file = File::create(path)?;
    file.write_all(code.to_token_stream().to_string().as_bytes())?;
    Ok(())
}

/// `Command::status` fails only when the process cannot start; a command that ran and exited
/// with a non-zero status is an error too.
fn check(command: &str, status: ExitStatus) -> Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(Error::CommandFailed {
            command: command.to_string(),
            status
        })
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use std::fs;

    #[test]
    fn check_accepts_a_successful_command() {
        let status = Command::new("cargo").arg("--version").status().unwrap();
        assert!(check("cargo --version", status).is_ok());
    }

    #[test]
    fn check_reports_a_failed_command() {
        let status = Command::new("cargo")
            .arg("no-such-subcommand-odra")
            .status()
            .unwrap();
        let err = check("cargo no-such-subcommand-odra", status).unwrap_err();
        assert!(
            matches!(&err, Error::CommandFailed { command, status } if command == "cargo no-such-subcommand-odra" && !status.success()),
            "{err:?}"
        );
        assert_eq!(
            err.to_string(),
            format!("`cargo no-such-subcommand-odra` failed: {status}")
        );
    }

    /// `cargo fmt` outside a crate exits with an error; `fmt` used to return `Ok` anyway (#798).
    #[test]
    fn fmt_reports_a_failure() {
        let dir = std::env::temp_dir().join(format!(
            "odra-wasm-client-builder-{}-fmt-no-crate",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let result = fmt(&dir);

        fs::remove_dir_all(&dir).unwrap();
        assert!(
            matches!(&result, Err(Error::CommandFailed { command, .. }) if command == "cargo fmt"),
            "{result:?}"
        );
    }
}
