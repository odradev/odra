use serde::Serialize;
use std::path::{Path, PathBuf};

pub fn build() {
    // Declare the cfg flags set below, so rustc's check-cfg does not report them as unexpected.
    println!("cargo::rustc-check-cfg=cfg(odra_module, values(any()))");
    // Allow the `odra_contract_schema` cfg flag to be set.
    println!("cargo::rustc-check-cfg=cfg(odra_contract_schema)");
    // Set for a split build of the whole crate (odra#953): the wasm parts export their functions
    // as `__odra__<crate>::<module>__<fn>` and read the contract schema cargo-odra writes after the
    // split.
    println!("cargo::rustc-check-cfg=cfg(odra_split_build)");
    println!("cargo::rustc-check-cfg=cfg(odra_backend, values(any()))");
    // Load flags.
    let selection = ModuleSelection::from_env();
    flags(&selection, std::env::var("ODRA_BACKEND").ok())
        .iter()
        .for_each(|flag| println!("{}", flag));
    contract_schema_flags(selection.own_module())
        .iter()
        .for_each(|flag| println!("{}", flag));
    contract_crates_flags()
        .iter()
        .for_each(|flag| println!("{}", flag));
    contract_schemas_flags(&selection)
        .iter()
        .for_each(|flag| println!("{}", flag));
}

/// Tells `odra-build` that the module to build is passed per crate; set by `cargo odra`.
const BUILD_PROTOCOL_ENV: &str = "ODRA_BUILD_PROTOCOL";
/// The first [`BUILD_PROTOCOL_ENV`] value with a per-crate module variable.
const PER_CRATE_PROTOCOL: u32 = 2;
/// The first [`BUILD_PROTOCOL_ENV`] value of a split build (odra#953): the per-crate variable
/// lists every contract of the crate, and the crate is built once for all of them.
const SPLIT_PROTOCOL: u32 = 3;
/// The `odra_module` of a crate that does not define the contract being built.
///
/// It is not a struct name, so it selects no module, and it is not empty, so the crate's
/// `bin/build_schema.rs` (`#[cfg(not(odra_module = ""))]`) still knows a contract is being built.
/// It is the same for every contract, which is the point: the crate is not rebuilt between them.
const OTHER_CRATE_MODULE: &str = "_";

/// The modules a [SPLIT_PROTOCOL] per-crate variable lists: `Erc20,Cep18`, with the spaces around
/// a name and empty entries ignored.
fn split_list(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|module| !module.is_empty())
}

/// Name of the variable that names the module of `crate_name` to build:
/// `ODRA_MODULE__odra_modules=Erc20`.
fn crate_module_env(crate_name: &str) -> String {
    format!("ODRA_MODULE__{}", crate_name.replace('-', "_"))
}

/// The module the crate is built for, and the environment variables that decide it.
///
/// Cargo rebuilds a crate whenever a variable its build script watches changes, even when the
/// script prints the same flags again. Watching the one `ODRA_MODULE` therefore rebuilds every
/// crate with this build script for every contract, also the crates that do not define it
/// (`odra-modules` in a project that uses it, say). So `cargo odra` also names the module in a
/// variable of the crate that defines it, and announces that with `ODRA_BUILD_PROTOCOL=2`; a
/// crate then watches its own variable only, and stays built while the contracts of other crates
/// are.
///
/// Without `ODRA_BUILD_PROTOCOL` (an older `cargo odra`, a manual build) `ODRA_MODULE` is used
/// as before.
///
/// With `ODRA_BUILD_PROTOCOL=3` the whole crate is built into one wasm and `cargo odra` cuts one
/// wasm per contract out of it (odra#953): the per-crate variable lists every contract the crate
/// defines, separated by commas (`ODRA_MODULE__odra_modules=Erc20,Cep18`, the contracts of
/// `Odra.toml` and the `child` of a factory), the crate gets one `odra_module` value per contract,
/// and the `odra_split_build` cfg, under which the macros export the functions as
/// `__odra__<crate>::<module>__<fn>` and take the contract schema `cargo odra` writes into the
/// split wasm.
#[derive(Debug, PartialEq, Eq)]
struct ModuleSelection {
    /// Values of the `odra_module` cfg: one, or under [SPLIT_PROTOCOL] one per contract.
    cfgs: Vec<String>,
    /// Variables to rebuild the crate on.
    watched: Vec<String>,
    /// Whether the crate may define the module: always under the plain `ODRA_MODULE`, which
    /// every crate sees, and only in the crate named by a per-crate variable.
    own: bool,
    /// Whether the crate is built for all of its contracts at once ([SPLIT_PROTOCOL]).
    split: bool,
    /// The crate's name as the macros see it (`CARGO_CRATE_NAME`): the library name, or the
    /// package name with `-` replaced by `_`.
    crate_name: String
}

impl ModuleSelection {
    fn from_env() -> Self {
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let package = std::env::var("CARGO_PKG_NAME").unwrap_or_default();
        let lib = lib_name(Path::new(&manifest_dir).join("Cargo.toml").as_path());
        Self::new(&package, lib.as_deref(), |name| std::env::var(name).ok())
    }

    /// `package` is the crate's package name and `lib` the name of its library, if the manifest
    /// gives it one. The macros gate a module on the library name (`CARGO_CRATE_NAME`), so that
    /// is the name the cfg value is built with, and the variable is read under both names.
    fn new(package: &str, lib: Option<&str>, env: impl Fn(&str) -> Option<String>) -> Self {
        let mut watched = vec![BUILD_PROTOCOL_ENV.to_string()];
        let protocol = env(BUILD_PROTOCOL_ENV)
            .and_then(|protocol| protocol.trim().parse::<u32>().ok())
            .unwrap_or_default();
        let crate_name = lib.unwrap_or(package).replace('-', "_");
        if protocol < PER_CRATE_PROTOCOL {
            watched.push("ODRA_MODULE".to_string());
            return Self {
                cfgs: vec![env("ODRA_MODULE").unwrap_or_default()],
                watched,
                own: true,
                split: false,
                crate_name
            };
        }
        let split = protocol >= SPLIT_PROTOCOL;

        let mut variables = vec![crate_module_env(&crate_name)];
        let package_variable = crate_module_env(package);
        if !variables.contains(&package_variable) {
            variables.push(package_variable);
        }
        let module = variables
            .iter()
            .filter_map(|variable| env(variable))
            .find(|module| !module.is_empty());
        watched.extend(variables);
        let modules: Vec<&str> = match &module {
            // Under the split protocol the variable is a list.
            Some(module) if split => split_list(module).collect(),
            Some(module) => vec![module.as_str()],
            None => vec![]
        };
        let mut cfgs: Vec<String> = modules
            .iter()
            .map(|module| format!("{}::{}", crate_name, module_file_name(module)))
            .collect();
        cfgs.sort();
        cfgs.dedup();
        let own = !cfgs.is_empty();
        if !own {
            cfgs.push(OTHER_CRATE_MODULE.to_string());
        }
        Self {
            cfgs,
            watched,
            own,
            split,
            crate_name
        }
    }

    /// The module to build, if this crate may be the one defining it.
    ///
    /// None in a split build: its contracts do not embed a schema file, `cargo odra` writes the
    /// schema into each split wasm instead.
    fn own_module(&self) -> Option<&str> {
        let module = self.cfgs.first().filter(|_| self.own && !self.split)?;
        (!module.is_empty()).then_some(module.as_str())
    }
}

/// The `name` of the `[lib]` section of the manifest at `manifest`, if it sets one.
///
/// A build script is told the package name but not the library name, and the two differ in a
/// crate with `[lib] name = ".."`. A line scan is enough for that one key and keeps a toml parser
/// out of every contract build.
fn lib_name(manifest: &Path) -> Option<String> {
    let content = std::fs::read_to_string(manifest).ok()?;
    lib_name_in(&content)
}

fn lib_name_in(manifest: &str) -> Option<String> {
    manifest
        .lines()
        // Without a `#` comment, so `[lib] # the library` is the header and `# [lib]` is not.
        .map(|line| line.split('#').next().unwrap_or(line).trim())
        .skip_while(|line| table_header(line) != Some("lib"))
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.strip_prefix("name"))
        .filter_map(|rest| rest.trim_start().strip_prefix('='))
        .map(|name| {
            let name = name.split('#').next().unwrap_or(name).trim();
            name.trim_matches(|c| c == '"' || c == '\'').to_string()
        })
        .find(|name| !name.is_empty())
}

/// The name of the table a manifest line (without its comment) opens, with the spaces inside the
/// brackets trimmed: `lib` for `[ lib ]`. `None` for any other line, an array of tables (`[[bin]]`)
/// included.
fn table_header(line: &str) -> Option<&str> {
    let header = line.strip_prefix('[')?.strip_suffix(']')?.trim();
    (!header.starts_with('[')).then_some(header)
}

const CONTRACT_SCHEMAS_DIR: &str = "resources/casper_contract_schemas";

/// Writes the contract schema of the module named by `ODRA_MODULE` to
/// `resources/casper_contract_schemas/<module>_schema.json`.
pub fn contract_schema<S: Serialize>(schema: S) {
    let module = std::env::var("ODRA_MODULE").expect("ODRA_MODULE environment variable is not set");

    write_schema_file(CONTRACT_SCHEMAS_DIR, &module, schema);
}

/// Writes the contract schema of every contract of a split build (odra#953) to
/// `resources/casper_contract_schemas/<module>_schema.json`, the same file
/// [`contract_schema`] writes for the module when it is built alone.
///
/// `schemas` pairs the crate-qualified module name (`odra_modules::Erc20`) with its schema;
/// `odra::write_contract_schemas!()` passes every contract the build enables.
///
/// # Panics
///
/// When two modules would write the same file (the same struct name in two crates), or a file
/// cannot be written.
pub fn contract_schemas<S: Serialize>(schemas: Vec<(&str, S)>) {
    let mut files = std::collections::BTreeMap::new();
    for (module, _) in &schemas {
        if let Some(other) = files.insert(schema_file_name(module), *module) {
            panic!(
                "{} and {} would both write {}: rename one of them",
                other,
                module,
                schema_file_name(module)
            );
        }
    }
    for (module, schema) in schemas {
        write_schema_file(CONTRACT_SCHEMAS_DIR, module, schema);
    }
}

/// Kept for the `bin/build_schema.rs` of projects generated before [`contract_schema`]: the legacy
/// schema is no longer written, only the contract schema.
#[doc(hidden)]
pub fn schema<B, S>(_legacy_schema: B, schema: S)
where
    B: Serialize,
    S: Serialize
{
    contract_schema(schema);
}

fn write_schema_file<T>(path: &str, module: &str, schema: T)
where
    T: Serialize
{
    let json = serde_json::to_string_pretty(&schema).expect("Failed to serialize schema to JSON");
    if !std::path::Path::new(path).exists() {
        std::fs::create_dir_all(path).expect("Failed to create resources directory");
    }
    let filename = Path::new(path).join(schema_file_name(module));
    let mut schema_file = std::fs::File::create(filename).expect("Failed to create schema file");

    std::io::Write::write_all(&mut schema_file, &json.into_bytes())
        .expect("Failed to write to schema file");
}

/// The struct part of an `ODRA_MODULE` value.
///
/// `cargo odra` passes a crate-qualified module name (`odra_modules::Erc20`), while a manual
/// build may pass the bare struct name (`Erc20`); both name the same schema file.
fn module_file_name(module: &str) -> &str {
    module.rsplit("::").next().unwrap_or(module)
}

/// The schema file name of an `ODRA_MODULE` value: `erc20_schema.json` for `Erc20` as well as for
/// `odra_modules::Erc20`. Both the writer and the build-script lookup go through here, so a
/// schema written for a module is also the one found when its wasm is built.
fn schema_file_name(module: &str) -> String {
    format!("{}_schema.json", to_snake_case(module_file_name(module)))
}

/// Looks for the schema file of `module` in `manifest_dir` and its ancestors (a workspace keeps
/// the schemas at its root). Returns the path found, or the path under `manifest_dir` where
/// the schema would be written.
fn find_contract_schema(manifest_dir: &Path, module: &str) -> Result<PathBuf, PathBuf> {
    let file_name = schema_file_name(module);
    manifest_dir
        .ancestors()
        .map(|dir| dir.join(CONTRACT_SCHEMAS_DIR).join(&file_name))
        .find(|path| path.is_file())
        .ok_or_else(|| manifest_dir.join(CONTRACT_SCHEMAS_DIR).join(&file_name))
}

fn to_snake_case(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut is_first = true;

    while let Some(c) = chars.next() {
        if c.is_uppercase() {
            if !is_first {
                if let Some(next) = chars.peek() {
                    if next.is_lowercase() {
                        result.push('_');
                    }
                }
            }
            result.push(c.to_lowercase().next().unwrap());
        } else {
            result.push(c);
        }
        is_first = false;
    }

    result
}

/// When building a wasm contract, looks for the module's contract schema file
/// (`resources/casper_contract_schemas/<module>_schema.json`) in the crate directory and its
/// ancestors (to support workspaces). If found, sets the `odra_contract_schema` cfg flag and
/// exposes the path of a minified copy via `ODRA_CONTRACT_SCHEMA_PATH`, so the schema is
/// embedded in the wasm and stored under the `__contract_schema` named key on install.
///
/// The file in `resources` stays pretty-printed for people and diffs; the embedded copy is
/// written to `OUT_DIR` without whitespace, so the wasm does not carry the indentation.
fn contract_schema_flags(module: Option<&str>) -> Vec<String> {
    let mut flags = vec![];
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return flags;
    }
    let Some(module) = module else {
        return flags;
    };
    let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        return flags;
    };
    match find_contract_schema(Path::new(&manifest_dir), module) {
        Ok(path) => {
            flags.push(format!("cargo:rerun-if-changed={}", path.display()));
            flags.push("cargo:rustc-cfg=odra_contract_schema".to_string());
            let out_dir = std::env::var("OUT_DIR").unwrap_or_default();
            let embedded = match minified_copy(&path, Path::new(&out_dir)) {
                Ok(minified) => minified,
                Err(err) => {
                    flags.push(format!(
                        "cargo:warning=Contract schema {} could not be minified ({}); embedding it as is.",
                        path.display(),
                        err
                    ));
                    path
                }
            };
            flags.push(format!(
                "cargo:rustc-env=ODRA_CONTRACT_SCHEMA_PATH={}",
                embedded.display()
            ));
        }
        Err(path) => {
            // Rerun once the schema gets generated.
            flags.push(format!("cargo:rerun-if-changed={}", path.display()));
            // Under the plain `ODRA_MODULE` dependencies are built with the same value, so warn
            // only in the crate that defines the contract.
            let contract = module_file_name(module);
            if !odra_toml_lists_contract(Path::new(&manifest_dir), contract) {
                return flags;
            }
            flags.push(format!(
                "cargo:warning=Contract schema for {} not found at {}. The contract will be built without an embedded schema. Run `cargo odra schema -c {}` to generate it.",
                module,
                path.display(),
                to_snake_case(contract)
            ));
        }
    }
    flags
}

/// Writes the JSON at `path` to `out_dir` under the same file name, without the whitespace
/// between tokens, and returns the path of the copy.
fn minified_copy(path: &Path, out_dir: &Path) -> Result<std::path::PathBuf, String> {
    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str::<serde_json::Value>(&content).map_err(|e| e.to_string())?;
    let file_name = path.file_name().ok_or("the schema path has no file name")?;
    let copy = out_dir.join(file_name);
    std::fs::write(&copy, minify_json(&content)).map_err(|e| e.to_string())?;
    Ok(copy)
}

/// Drops the whitespace outside string literals of a valid JSON document, keeping the keys in
/// their order.
fn minify_json(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let mut in_string = false;
    let mut escaped = false;
    for c in json.chars() {
        if in_string {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if !c.is_whitespace() {
            out.push(c);
        }
    }
    out
}

/// The `Odra.toml` closest to `dir`: in the directory itself or in one of its ancestors (a
/// workspace keeps it at its root).
fn find_odra_toml(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .map(|dir| dir.join("Odra.toml"))
        .find(|path| path.is_file())
}

/// The `fqn` of every contract an `Odra.toml` lists, and the `child` of every factory
/// (`child = "my_crate::Counter"`, the contract a factory installs, built with it), without a
/// trailing `#` comment and the quotes, double or single.
fn odra_toml_fqns(odra_toml: &str) -> impl Iterator<Item = &str> {
    odra_toml_values(odra_toml, &["fqn", "child"])
}

/// The values of the keys `keys` (`fqn`, `child`) in an `Odra.toml`, in the order they appear,
/// without a trailing `#` comment and the quotes, double or single.
fn odra_toml_values<'a>(
    odra_toml: &'a str,
    keys: &'a [&'a str]
) -> impl Iterator<Item = &'a str> + 'a {
    odra_toml
        .lines()
        .filter_map(move |line| {
            let line = line.trim();
            keys.iter().find_map(|key| line.strip_prefix(key))
        })
        .filter_map(|rest| rest.trim_start().strip_prefix('='))
        .map(|fqn| {
            let fqn = fqn.split('#').next().unwrap_or(fqn).trim();
            fqn.trim_matches(|c| c == '"' || c == '\'')
        })
}

/// Checks if the `Odra.toml` closest to `dir` lists a contract named `contract_name`
/// (the last segment of its `fqn`).
fn odra_toml_lists_contract(dir: &Path, contract_name: &str) -> bool {
    let Some(content) = find_odra_toml(dir).and_then(|path| std::fs::read_to_string(path).ok())
    else {
        return false;
    };
    let lists = odra_toml_fqns(&content).any(|fqn| fqn.rsplit("::").next() == Some(contract_name));
    lists
}

/// The file `odra::link_contract_crates!()` includes, written to `OUT_DIR`.
const CONTRACT_CRATES_FILE: &str = "odra_contract_crates.rs";

/// Writes [`CONTRACT_CRATES_FILE`]: an `extern crate` item for every dependency of the crate that
/// `Odra.toml` lists a contract of (`fqn = "odra_modules::erc20::Erc20"`).
///
/// Rust links a dependency only into a crate that refers to it, so a crate that builds a
/// contract of a dependency without using it gets a wasm without entry points. The
/// `bin/build_contract.rs` and `bin/build_schema.rs` include the file with
/// `odra::link_contract_crates!()`, which is that reference, kept up to date with `Odra.toml`.
///
/// The file is always written, also empty, so the `include!` never fails.
fn contract_crates_flags() -> Vec<String> {
    let mut flags = vec![];
    let (Ok(manifest_dir), Ok(out_dir)) = (
        std::env::var("CARGO_MANIFEST_DIR"),
        std::env::var("OUT_DIR")
    ) else {
        return flags;
    };
    let manifest_dir = Path::new(&manifest_dir);
    let manifest = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap_or_default();
    let odra_toml = find_odra_toml(manifest_dir);
    let contracts = odra_toml
        .as_ref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    if let Some(path) = &odra_toml {
        flags.push(format!("cargo:rerun-if-changed={}", path.display()));
    }

    let source = contract_crates_source(&contract_crates(&contracts, &manifest));
    let file = Path::new(&out_dir).join(CONTRACT_CRATES_FILE);
    // Left alone when it already says the same, so its mtime does not make rustc rebuild the
    // binaries that include it.
    if std::fs::read_to_string(&file).ok().as_deref() != Some(source.as_str()) {
        if let Err(err) = std::fs::write(&file, source) {
            flags.push(format!(
                "cargo:warning={} could not be written: {}",
                file.display(),
                err
            ));
        }
    }
    flags
}

/// The file `odra::write_contract_schemas!()` includes in a split build, written to `OUT_DIR`.
const CONTRACT_SCHEMAS_FILE: &str = "odra_contract_schemas.rs";

/// Writes [`CONTRACT_SCHEMAS_FILE`]: under [SPLIT_PROTOCOL], on the host, a block that calls the
/// schema function of every contract the build enables (`__odra_schema__<crate>::<module>`,
/// emitted by `#[odra::module]`) and passes the schemas to [`contract_schemas`], so
/// `bin/build_schema.rs` writes the schemas of all contracts in one run (odra#953). Otherwise an
/// empty block. Returns the flags to print: the dependency crates' variables it read.
fn contract_schemas_flags(selection: &ModuleSelection) -> Vec<String> {
    let mut flags = vec![];
    let Ok(out_dir) = std::env::var("OUT_DIR") else {
        return flags;
    };
    let host = std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32");
    let modules = if host && selection.split {
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let manifest_dir = Path::new(&manifest_dir);
        let manifest = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap_or_default();
        let odra_toml =
            find_odra_toml(manifest_dir).and_then(|path| std::fs::read_to_string(path).ok());
        let (modules, watched) =
            split_schema_modules(selection, odra_toml.as_deref(), &manifest, |name| {
                std::env::var(name).ok()
            });
        flags.extend(
            watched
                .iter()
                .map(|variable| format!("cargo:rerun-if-env-changed={}", variable))
        );
        modules
    } else {
        vec![]
    };

    let source = contract_schemas_source(&modules);
    let file = Path::new(&out_dir).join(CONTRACT_SCHEMAS_FILE);
    // Left alone when it already says the same, like the contract crates file.
    if std::fs::read_to_string(&file).ok().as_deref() != Some(source.as_str()) {
        if let Err(err) = std::fs::write(&file, source) {
            flags.push(format!(
                "cargo:warning={} could not be written: {}",
                file.display(),
                err
            ));
        }
    }
    flags
}

/// The contracts of a split build whose schemas `bin/build_schema.rs` writes, as
/// `<crate>::<module>`, sorted, and the variables read to find them.
///
/// These are the modules the build enables: the crate's own (`selection`) and those of the
/// dependency crates `Odra.toml` lists contracts of (their per-crate variable, which this crate
/// watches from now on, as its binary links their schema functions). With an `Odra.toml`, only
/// the modules it lists as a contract (`fqn`) are kept: a factory's `child` is built along, but
/// has no schema file of its own, as today.
fn split_schema_modules(
    selection: &ModuleSelection,
    odra_toml: Option<&str>,
    manifest: &str,
    env: impl Fn(&str) -> Option<String>
) -> (Vec<String>, Vec<String>) {
    if !selection.split {
        return (vec![], vec![]);
    }
    let own_crate = selection.crate_name.as_str();
    let mut modules: Vec<String> = if selection.own {
        selection.cfgs.clone()
    } else {
        vec![]
    };
    let mut watched = vec![];
    let dependencies = contract_crates(odra_toml.unwrap_or_default(), manifest);
    for dependency in dependencies.iter().filter(|name| *name != own_crate) {
        let variable = crate_module_env(dependency);
        if let Some(list) = env(&variable) {
            modules.extend(
                split_list(&list)
                    .map(|module| format!("{}::{}", dependency, module_file_name(module)))
            );
        }
        watched.push(variable);
    }
    if let Some(odra_toml) = odra_toml {
        let all_dependencies = dependency_names(manifest);
        let contracts: Vec<String> = odra_toml_values(odra_toml, &["fqn"])
            .map(|fqn| {
                let first = fqn.split("::").next().unwrap_or(fqn).replace('-', "_");
                let defining = if all_dependencies.contains(&first) {
                    first
                } else {
                    own_crate.to_string()
                };
                format!("{}::{}", defining, module_file_name(fqn))
            })
            .collect();
        modules.retain(|module| contracts.contains(module));
    }
    modules.sort();
    modules.dedup();
    (modules, watched)
}

/// The content of [`CONTRACT_SCHEMAS_FILE`] for the contracts `modules` (`<crate>::<module>`).
fn contract_schemas_source(modules: &[String]) -> String {
    let mut source = String::from(
        "// Generated by odra-build: the contracts of a split build whose schemas\n\
         // `odra::write_contract_schemas!()` writes (odra#953).\n{\n"
    );
    if !modules.is_empty() {
        source.push_str("    extern \"Rust\" {\n");
        for (index, module) in modules.iter().enumerate() {
            source.push_str(&format!(
                "        #[link_name = \"__odra_schema__{}\"]\n        \
                 fn __odra_contract_schema_{}() -> odra::schema::casper_contract_schema::ContractSchema;\n",
                module, index
            ));
        }
        source.push_str("    }\n    odra_build::contract_schemas(vec![\n");
        for (index, module) in modules.iter().enumerate() {
            source.push_str(&format!(
                "        (\"{}\", unsafe {{ __odra_contract_schema_{}() }}),\n",
                module, index
            ));
        }
        source.push_str("    ]);\n");
    }
    source.push_str("}\n");
    source
}

/// The dependencies of the crate with the manifest `manifest` that the `Odra.toml` content
/// `odra_toml` lists a contract of, as crate names, sorted.
fn contract_crates(odra_toml: &str, manifest: &str) -> Vec<String> {
    let dependencies = dependency_names(manifest);
    let mut crates: Vec<String> = odra_toml_fqns(odra_toml)
        .filter_map(|fqn| fqn.split("::").next())
        .map(|first| first.replace('-', "_"))
        .filter(|first| dependencies.contains(first))
        .collect();
    crates.sort();
    crates.dedup();
    crates
}

fn contract_crates_source(crates: &[String]) -> String {
    let mut source = String::from(
        "// Generated by odra-build from Odra.toml: the dependency crates that define contracts.\n"
    );
    for name in crates {
        // `as _`: the binary may also name the crate itself (`use odra_modules;`).
        source.push_str(&format!("extern crate {} as _;\n", name));
    }
    source
}

/// The crate names of the `[dependencies]` of a manifest, with `-` replaced by `_`.
///
/// Only what is certainly a dependency of the crate's binaries: optional dependencies (they may
/// be disabled) and those of a `[target.*]` table (they may be for another target) are left
/// out, as an `extern crate` of a crate that is not there does not compile. A dependency that is
/// left out has to be named by hand, as before.
///
/// A line scan, like the other manifest lookups here: it keeps a toml parser out of every
/// contract build.
fn dependency_names(manifest: &str) -> Vec<String> {
    enum Section {
        Dependencies,
        /// `[dependencies.<name>]`
        Dependency,
        Other
    }
    let mut names: Vec<String> = vec![];
    let mut section = Section::Other;
    for line in manifest.lines() {
        let line = line.split('#').next().unwrap_or(line).trim();
        if let Some(header) = line.strip_prefix('[') {
            let header = header.trim_end_matches(']').trim();
            section = if header == "dependencies" {
                Section::Dependencies
            } else if let Some(name) = header.strip_prefix("dependencies.") {
                names.push(crate_name_of_key(name));
                Section::Dependency
            } else {
                Section::Other
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match section {
            Section::Dependencies => {
                let optional = value.replace(' ', "").contains("optional=true")
                    || (key.ends_with(".optional") && value == "true");
                // `name = ..`, or a dotted key: `name.workspace = true`.
                let name = crate_name_of_key(key.split('.').next().unwrap_or(key));
                if optional {
                    names.retain(|known| *known != name);
                } else if !names.contains(&name) {
                    names.push(name);
                }
            }
            Section::Dependency if key == "optional" && value == "true" => {
                names.pop();
            }
            _ => {}
        }
    }
    names
}

fn crate_name_of_key(key: &str) -> String {
    key.trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .replace('-', "_")
}

fn flags(selection: &ModuleSelection, backend: Option<String>) -> Vec<String> {
    let mut flags: Vec<String> = selection
        .watched
        .iter()
        .map(|variable| format!("cargo:rerun-if-env-changed={}", variable))
        .collect();
    flags.extend(
        selection
            .cfgs
            .iter()
            .map(|cfg| format!("cargo:rustc-cfg=odra_module=\"{}\"", cfg))
    );
    if selection.split {
        flags.push("cargo:rustc-cfg=odra_split_build".to_string());
    }

    flags.push("cargo:rerun-if-env-changed=ODRA_BACKEND".to_string());
    flags.push(format!(
        "cargo:rustc-cfg=odra_backend=\"{}\"",
        backend.unwrap_or_default()
    ));

    flags
}

#[cfg(test)]
mod test {
    #[test]
    fn test_odra_toml_lists_contract() {
        let root = std::env::temp_dir().join(format!("odra-build-test-{}", std::process::id()));
        let member = root.join("member");
        std::fs::create_dir_all(&member).unwrap();
        std::fs::write(
            root.join("Odra.toml"),
            "[[contracts]]\nfqn = \"features::storage::variable::DogContract\"\n\n[[contracts]]\nfqn=\"Counter\"\n\
             [[contracts]]\nfqn = \"odra_modules::erc20::Erc20\" # erc20\n\
             [[contracts]]\nfqn = \"Bare\"# x\n[[contracts]]\nfqn = 'odra_modules::cep18_token::Cep18'\n"
        )
        .unwrap();

        // Found in the crate directory and in its ancestors.
        assert!(super::odra_toml_lists_contract(&root, "DogContract"));
        assert!(super::odra_toml_lists_contract(&member, "DogContract"));
        assert!(super::odra_toml_lists_contract(&root, "Counter"));
        // A trailing comment and single quotes are not part of the fqn (#773).
        assert!(super::odra_toml_lists_contract(&root, "Erc20"));
        assert!(super::odra_toml_lists_contract(&root, "Bare"));
        assert!(super::odra_toml_lists_contract(&root, "Cep18"));
        // Only the last segment of the fqn matches.
        assert!(!super::odra_toml_lists_contract(&root, "variable"));
        assert!(!super::odra_toml_lists_contract(&root, "Dog"));

        std::fs::remove_dir_all(&root).unwrap();
        // No Odra.toml at all.
        assert!(!super::odra_toml_lists_contract(&root, "DogContract"));
    }

    #[test]
    fn test_minified_copy() {
        let root = std::env::temp_dir().join(format!("odra-build-minify-{}", std::process::id()));
        let out_dir = root.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();
        let schema = root.join("counter_schema.json");
        std::fs::write(
            &schema,
            "{\n  \"name\": \"Counter\",\n  \"errors\": [ ]\n}\n"
        )
        .unwrap();

        let copy = super::minified_copy(&schema, &out_dir).unwrap();
        assert_eq!(copy, out_dir.join("counter_schema.json"));
        assert_eq!(
            std::fs::read_to_string(copy).unwrap(),
            "{\"name\":\"Counter\",\"errors\":[]}"
        );
        // Whitespace and escaped quotes inside strings are kept.
        assert_eq!(
            super::minify_json("{ \"a\" : \"x y \\\" z\" ,\n \"b\": 1 }"),
            "{\"a\":\"x y \\\" z\",\"b\":1}"
        );

        std::fs::write(&schema, "not json").unwrap();
        assert!(super::minified_copy(&schema, &out_dir).is_err());

        std::fs::remove_dir_all(&root).unwrap();
    }

    fn selection(package: &str, lib: Option<&str>, env: &[(&str, &str)]) -> super::ModuleSelection {
        super::ModuleSelection::new(package, lib, |name| {
            env.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        })
    }

    #[test]
    fn test_flags() {
        let flags = super::flags(&selection("my-token", None, &[]), None);
        assert_eq!(
            flags,
            vec![
                "cargo:rerun-if-env-changed=ODRA_BUILD_PROTOCOL",
                "cargo:rerun-if-env-changed=ODRA_MODULE",
                "cargo:rustc-cfg=odra_module=\"\"",
                "cargo:rerun-if-env-changed=ODRA_BACKEND",
                "cargo:rustc-cfg=odra_backend=\"\""
            ]
        );

        let flags = super::flags(
            &selection("my-token", None, &[("ODRA_MODULE", "test")]),
            Some("backend_test".to_string())
        );
        assert_eq!(flags[2], "cargo:rustc-cfg=odra_module=\"test\"");
        assert_eq!(flags[4], "cargo:rustc-cfg=odra_backend=\"backend_test\"");
    }

    /// Without `ODRA_BUILD_PROTOCOL` (or with a value older than the per-crate one) the crate
    /// is built for `ODRA_MODULE`, whatever crate it names.
    #[test]
    fn test_module_selection_plain() {
        for protocol in [None, Some("1"), Some(""), Some("two")] {
            let mut env = vec![
                ("ODRA_MODULE", "odra_modules::Erc20"),
                ("ODRA_MODULE__my_token", "Token"),
            ];
            if let Some(protocol) = protocol {
                env.push(("ODRA_BUILD_PROTOCOL", protocol));
            }
            let selection = selection("my-token", None, &env);
            assert_eq!(selection.cfgs, ["odra_modules::Erc20"]);
            assert_eq!(selection.watched, ["ODRA_BUILD_PROTOCOL", "ODRA_MODULE"]);
            assert_eq!(selection.own_module(), Some("odra_modules::Erc20"));
        }
        assert_eq!(selection("my-token", None, &[]).own_module(), None);
    }

    /// With `ODRA_BUILD_PROTOCOL=2` a crate watches its own variable instead of `ODRA_MODULE`,
    /// and one that does not define the contract gets the same placeholder for every contract.
    #[test]
    fn test_module_selection_per_crate() {
        let env = [
            ("ODRA_BUILD_PROTOCOL", "2"),
            ("ODRA_MODULE", "my_token::Token"),
            ("ODRA_MODULE__my_token", "Token")
        ];
        let defining = selection("my-token", None, &env);
        assert_eq!(defining.cfgs, ["my_token::Token"]);
        assert_eq!(
            defining.watched,
            ["ODRA_BUILD_PROTOCOL", "ODRA_MODULE__my_token"]
        );
        assert_eq!(defining.own_module(), Some("my_token::Token"));

        let other = selection("odra-modules", None, &env);
        assert_eq!(other.cfgs, ["_"]);
        assert_eq!(
            other.watched,
            ["ODRA_BUILD_PROTOCOL", "ODRA_MODULE__odra_modules"]
        );
        assert_eq!(other.own_module(), None);

        // A crate-qualified value names the same module.
        let qualified = [
            ("ODRA_BUILD_PROTOCOL", "2"),
            ("ODRA_MODULE__my_token", "my_token::Token")
        ];
        assert_eq!(
            selection("my-token", None, &qualified).cfgs,
            ["my_token::Token"]
        );
        // An empty variable selects nothing.
        let empty = [("ODRA_BUILD_PROTOCOL", "2"), ("ODRA_MODULE__my_token", "")];
        assert_eq!(selection("my-token", None, &empty).cfgs, ["_"]);
    }

    /// With `ODRA_BUILD_PROTOCOL=3` the per-crate variable lists every contract of the crate:
    /// one `odra_module` value each, the `odra_split_build` cfg, and no embedded schema.
    #[test]
    fn test_module_selection_split() {
        let env = [
            ("ODRA_BUILD_PROTOCOL", "3"),
            (
                "ODRA_MODULE__odra_modules",
                "Erc20, odra_modules::Cep18,,Erc20"
            ),
            ("ODRA_MODULE__my_token", "Token")
        ];
        let defining = selection("odra-modules", None, &env);
        assert_eq!(
            defining.cfgs,
            ["odra_modules::Cep18", "odra_modules::Erc20"]
        );
        assert!(defining.split);
        assert_eq!(
            defining.watched,
            ["ODRA_BUILD_PROTOCOL", "ODRA_MODULE__odra_modules"]
        );
        assert_eq!(defining.own_module(), None);
        assert_eq!(
            super::flags(&defining, None),
            [
                "cargo:rerun-if-env-changed=ODRA_BUILD_PROTOCOL",
                "cargo:rerun-if-env-changed=ODRA_MODULE__odra_modules",
                "cargo:rustc-cfg=odra_module=\"odra_modules::Cep18\"",
                "cargo:rustc-cfg=odra_module=\"odra_modules::Erc20\"",
                "cargo:rustc-cfg=odra_split_build",
                "cargo:rerun-if-env-changed=ODRA_BACKEND",
                "cargo:rustc-cfg=odra_backend=\"\""
            ]
        );

        // A crate that defines none of the contracts keeps the placeholder, still split.
        let other = selection("other-crate", None, &env);
        assert_eq!(other.cfgs, ["_"]);
        assert!(other.split);
        assert!(
            super::flags(&other, None).contains(&"cargo:rustc-cfg=odra_split_build".to_string())
        );

        // Under protocol 2 a comma is not a list separator: nothing changes for today's builds.
        let per_crate = selection(
            "my-token",
            None,
            &[
                ("ODRA_BUILD_PROTOCOL", "2"),
                ("ODRA_MODULE__my_token", "Token")
            ]
        );
        assert!(!per_crate.split);
        assert!(!super::flags(&per_crate, None)
            .contains(&"cargo:rustc-cfg=odra_split_build".to_string()));
    }

    /// The macros gate a module on the library name, so the cfg value is built with it; the
    /// variable may be named after the library or the package.
    #[test]
    fn test_module_selection_with_lib_name() {
        for variable in ["ODRA_MODULE__token_lib", "ODRA_MODULE__my_token"] {
            let env = [("ODRA_BUILD_PROTOCOL", "2"), (variable, "Token")];
            let selection = selection("my-token", Some("token_lib"), &env);
            assert_eq!(selection.cfgs, ["token_lib::Token"]);
            assert_eq!(
                selection.watched,
                [
                    "ODRA_BUILD_PROTOCOL",
                    "ODRA_MODULE__token_lib",
                    "ODRA_MODULE__my_token"
                ]
            );
        }
    }

    #[test]
    fn test_lib_name_in() {
        let name = super::lib_name_in;
        assert_eq!(name("[package]\nname = \"my-token\"\n"), None);
        assert_eq!(
            name("[package]\nname = \"my-token\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n"),
            None
        );
        assert_eq!(
            name("[package]\nname = \"my-token\"\n[lib]\npath = \"src/lib.rs\"\nname = \"token_lib\" # the lib\n"),
            Some("token_lib".to_string())
        );
        assert_eq!(
            name("[lib]\nname=\'token_lib\'\n[[bin]]\nname = \"my_token_build_contract\"\n"),
            Some("token_lib".to_string())
        );
        // Only the `[lib]` section counts.
        assert_eq!(
            name("[lib]\ntest = false\n[[bin]]\nname = \"my_token_build_contract\"\n"),
            None
        );
        // A header with a comment or spaces inside the brackets (#779).
        assert_eq!(
            name("[package]\nname = \"my-token\"\n[lib] # the lib\nname = \"token_lib\"\n"),
            Some("token_lib".to_string())
        );
        assert_eq!(
            name("[package]\nname = \"my-token\"\n[ lib ]\nname = \"token_lib\"\n"),
            Some("token_lib".to_string())
        );
        assert_eq!(
            name("[package]\nname = \"my-token\"\n  [lib]#x\nname = \"token_lib\"\n"),
            Some("token_lib".to_string())
        );
        // A commented-out header or key, and a table that only starts with `lib`.
        assert_eq!(name("# [lib]\nname = \"token_lib\"\n"), None);
        assert_eq!(name("[lib]\n# name = \"token_lib\"\n"), None);
        assert_eq!(name("[library]\nname = \"token_lib\"\n"), None);
        assert_eq!(name("[[lib]]\nname = \"token_lib\"\n"), None);
    }

    #[test]
    fn test_table_header() {
        let header = super::table_header;
        assert_eq!(header("[lib]"), Some("lib"));
        assert_eq!(header("[ lib ]"), Some("lib"));
        assert_eq!(header("[dependencies.serde]"), Some("dependencies.serde"));
        assert_eq!(header("[[bin]]"), None);
        assert_eq!(header("[ [bin] ]"), None);
        assert_eq!(header("[lib"), None);
        assert_eq!(header("name = \"[lib]\""), None);
        assert_eq!(header(""), None);
    }

    #[test]
    fn test_dependency_names() {
        let manifest = r#"
[package]
name = "my-token"   # not a dependency

[dependencies]
odra = { workspace = true }
odra-modules = "2.11.0" # with a comment
"quoted-name" = { version = "1", features = [
    "std",
] }
dotted.workspace = true
optional-dep = { version = "1", optional = true }
dotted-optional.version = "1"
dotted-optional.optional = true

[dependencies.table-dep]
version = "1"

[dependencies.optional-table-dep]
version = "1"
optional = true

[dev-dependencies]
odra-test = "2.11.0"

[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
odra-build = { workspace = true }

[[bin]]
name = "my_token_build_contract"
"#;
        assert_eq!(
            super::dependency_names(manifest),
            ["odra", "odra_modules", "quoted_name", "dotted", "table_dep"]
        );
    }

    #[test]
    fn test_contract_crates() {
        let manifest = "[dependencies]\nodra = \"2\"\nodra-modules = \"2\"\nother = \"1\"\n";
        let odra_toml = r#"
[[contracts]]
fqn = "my_token::token::Token"

[[contracts]]
fqn = "odra_modules::erc20::Erc20"

[[contracts]]
fqn = "odra_modules::cep18_token::Cep18"

[[contracts]]
fqn = "not_a_dependency::Contract"

[[contracts]]
fqn = "Bare"
"#;
        let crates = super::contract_crates(odra_toml, manifest);
        assert_eq!(crates, ["odra_modules"]);
        assert_eq!(
            super::contract_crates_source(&crates)
                .lines()
                .skip(1)
                .collect::<Vec<_>>(),
            ["extern crate odra_modules as _;"]
        );
        assert!(super::contract_crates("", manifest).is_empty());
        assert_eq!(super::contract_crates_source(&[]).lines().count(), 1);

        // A trailing comment and single quotes (#773).
        let manifest = "[dependencies]\nodra = \"2\"\nmy-dep = \"1\"\n";
        let odra_toml = "[[contracts]]\nfqn = 'my_dep::Token' # x\n";
        assert_eq!(super::contract_crates(odra_toml, manifest), ["my_dep"]);
        // A factory's child from a dependency links that dependency too.
        let odra_toml = "[[contracts]]\nfqn = 'Factory'\nchild = \"my_dep::Child\"\n";
        assert_eq!(super::contract_crates(odra_toml, manifest), ["my_dep"]);
    }

    /// A split build writes the schemas of the contracts it enables, its own and those of the
    /// dependency crates Odra.toml lists, but not of a factory's `child`.
    #[test]
    fn test_split_schema_modules() {
        let manifest = "[dependencies]\nodra = \"2\"\nodra-modules = { path = \"../modules\" }\n";
        let odra_toml = "[[contracts]]\nfqn = \"contracts::token::Token\"\n\
                         [[contracts]]\nfqn = \"factory::CounterFactory\"\nchild = \"factory::Counter\"\n\
                         [[contracts]]\nfqn = \"odra_modules::erc20::Erc20\"\n";
        let env = [
            ("ODRA_BUILD_PROTOCOL", "3"),
            ("ODRA_MODULE__my_token", "Token,CounterFactory,Counter"),
            ("ODRA_MODULE__odra_modules", "Erc20")
        ];
        let lookup = |name: &str| {
            env.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        };
        let own = selection("my-token", None, &env);
        assert_eq!(
            super::split_schema_modules(&own, Some(odra_toml), manifest, lookup),
            (
                vec![
                    "my_token::CounterFactory".to_string(),
                    "my_token::Token".to_string(),
                    "odra_modules::Erc20".to_string()
                ],
                vec!["ODRA_MODULE__odra_modules".to_string()]
            )
        );
        // Without an Odra.toml no dependency is known and nothing is left out.
        assert_eq!(
            super::split_schema_modules(&own, None, manifest, lookup).0,
            [
                "my_token::Counter",
                "my_token::CounterFactory",
                "my_token::Token"
            ]
        );
        // A contract the build does not enable (`cargo odra build -c Token`) is not linked.
        let only_token = [
            ("ODRA_BUILD_PROTOCOL", "3"),
            ("ODRA_MODULE__my_token", "Token")
        ];
        let selected = selection("my-token", None, &only_token);
        assert_eq!(
            super::split_schema_modules(&selected, Some(odra_toml), manifest, |name| {
                only_token
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value.to_string())
            })
            .0,
            ["my_token::Token"]
        );
        // Not a split build: no schema list.
        let per_crate = selection("my-token", None, &[("ODRA_BUILD_PROTOCOL", "2")]);
        assert_eq!(
            super::split_schema_modules(&per_crate, Some(odra_toml), manifest, lookup),
            (vec![], vec![])
        );
    }

    #[test]
    fn test_contract_schemas_source() {
        assert!(super::contract_schemas_source(&[]).ends_with("{\n}\n"));
        let source = super::contract_schemas_source(&[
            "my_token::Token".to_string(),
            "odra_modules::Erc20".to_string()
        ]);
        assert!(source.contains(
            "#[link_name = \"__odra_schema__odra_modules::Erc20\"]\n        fn __odra_contract_schema_1() -> odra::schema::casper_contract_schema::ContractSchema;"
        ));
        assert!(source.contains("(\"my_token::Token\", unsafe { __odra_contract_schema_0() }),"));
        assert!(source.contains("odra_build::contract_schemas(vec!["));
    }

    #[test]
    #[should_panic(expected = "would both write erc20_schema.json")]
    fn test_contract_schemas_rejects_two_modules_with_one_file() {
        super::contract_schemas(vec![("my_token::Erc20", 1), ("odra_modules::Erc20", 2)]);
    }

    #[test]
    fn test_odra_toml_fqns() {
        let odra_toml = r##"
[[contracts]]
fqn = "odra_modules::erc20::Erc20" # erc20
[[contracts]]
fqn='odra_modules::cep18_token::Cep18'
[[contracts]]
fqn = "Bare"# no space before the comment
[[contracts]]
fqn = Unquoted
# fqn = "commented_out::Contract"
[[contracts]]
fqn = "counter::CounterFactory"
child = "counter::Counter" # the factory's child
children = ["not::AKey"]
"##;
        assert_eq!(
            super::odra_toml_fqns(odra_toml).collect::<Vec<_>>(),
            [
                "odra_modules::erc20::Erc20",
                "odra_modules::cep18_token::Cep18",
                "Bare",
                "Unquoted",
                "counter::CounterFactory",
                "counter::Counter"
            ]
        );
    }

    #[test]
    fn test_schema_file_name() {
        let name = super::schema_file_name;
        assert_eq!(name("Erc20"), "erc20_schema.json");
        assert_eq!(name("odra_modules::Erc20"), "erc20_schema.json");
        assert_eq!(name("odra_modules::Cep18"), "cep18_schema.json");
        assert_eq!(
            name("odra_examples::PartyContract"),
            "party_contract_schema.json"
        );
    }

    /// The build script looks the schema up under the crate-qualified `ODRA_MODULE` that
    /// `cargo odra` passes; snake-casing the whole value used to look for
    /// `odra_modules::_erc20_schema.json` and silently build without the schema.
    #[test]
    fn test_find_contract_schema() {
        let root = std::env::temp_dir().join(format!("odra-build-find-{}", std::process::id()));
        let member = root.join("member");
        let schemas = root.join(super::CONTRACT_SCHEMAS_DIR);
        std::fs::create_dir_all(&member).unwrap();
        std::fs::create_dir_all(&schemas).unwrap();
        let erc20 = schemas.join("erc20_schema.json");
        std::fs::write(&erc20, "{}").unwrap();

        // Found under the bare and the qualified name, from the root and from a member.
        assert_eq!(
            super::find_contract_schema(&root, "Erc20"),
            Ok(erc20.clone())
        );
        assert_eq!(
            super::find_contract_schema(&root, "odra_modules::Erc20"),
            Ok(erc20.clone())
        );
        assert_eq!(
            super::find_contract_schema(&member, "odra_modules::Erc20"),
            Ok(erc20)
        );
        // Missing: the path the schema would be written to, in the crate being built.
        assert_eq!(
            super::find_contract_schema(&member, "odra_modules::Cep18"),
            Err(member
                .join(super::CONTRACT_SCHEMAS_DIR)
                .join("cep18_schema.json"))
        );

        std::fs::remove_dir_all(&root).unwrap();
    }
}
