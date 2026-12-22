use syn::parse_quote;

pub fn odra_module(name: &str) -> syn::Attribute {
    odra_module_of_crate(&current_crate_name(), name)
}

fn odra_module_of_crate(crate_name: &str, name: &str) -> syn::Attribute {
    let qualified = format!("{}::{}", crate_name, name);
    parse_quote!(#[cfg(any(odra_module = #name, odra_module = #qualified))])
}

/// The attributes that export a function generated for module `name` from the wasm.
///
/// In a build of one contract (cargo-odra 0.2, `ODRA_BUILD_PROTOCOL` 2 or unset) the function is
/// exported under its own name (`#[no_mangle]`). With the `odra_split_build` cfg the whole crate is
/// built into one wasm (odra#953), so every contract's functions are in it and plain names would
/// collide (every contract has a `call`): the function is exported as
/// `__odra__<crate>::<module>__<fn>` instead, and cargo-odra cuts one wasm per contract out of the
/// result, keeping that contract's exports under their plain names.
pub fn wasm_export(name: &str, fn_name: &str) -> Vec<syn::Attribute> {
    wasm_export_of_crate(&current_crate_name(), name, fn_name)
}

fn wasm_export_of_crate(crate_name: &str, name: &str, fn_name: &str) -> Vec<syn::Attribute> {
    let export_name = split_export_name(crate_name, name, fn_name);
    vec![
        parse_quote!(#[cfg_attr(not(odra_split_build), no_mangle)]),
        parse_quote!(#[cfg_attr(odra_split_build, export_name = #export_name)]),
    ]
}

/// The attributes that make the contract schema function of module `name` (compiled on the host
/// only) a symbol the crate's `bin/build_schema.rs` links to.
///
/// In a build of one contract it is `casper_contract_schema` (`#[no_mangle]`). With the
/// `odra_split_build` cfg every contract of the crate is compiled in at once, so the function is
/// named `__odra_schema__<crate>::<module>` instead, and `odra::write_contract_schemas!()` calls
/// it for every contract (odra#953).
pub fn schema_export(name: &str) -> Vec<syn::Attribute> {
    host_export_of_crate(&current_crate_name(), "schema", name)
}

/// Like [schema_export], for the `module_schema` function of the contract blueprint:
/// `__odra_blueprint__<crate>::<module>` with the `odra_split_build` cfg.
pub fn blueprint_export(name: &str) -> Vec<syn::Attribute> {
    host_export_of_crate(&current_crate_name(), "blueprint", name)
}

/// `#[no_mangle]`, or `#[export_name = "__odra_<kind>__<crate>::<module>"]` in a split build.
fn host_export_of_crate(crate_name: &str, kind: &str, name: &str) -> Vec<syn::Attribute> {
    let export_name = format!("__odra_{}__{}::{}", kind, crate_name, name);
    vec![
        parse_quote!(#[cfg_attr(not(odra_split_build), no_mangle)]),
        parse_quote!(#[cfg_attr(odra_split_build, export_name = #export_name)]),
    ]
}

/// `__odra__<crate>::<module>__<fn>`, the export of `fn_name` of module `name` in a split build.
fn split_export_name(crate_name: &str, name: &str, fn_name: &str) -> String {
    format!("__odra__{}::{}__{}", crate_name, name, fn_name)
}

/// The `#[cfg(..)]` attributes among `attrs`, to be copied onto everything the macro generates
/// for the item they are on, so that the generated code goes away with the item.
pub fn cfg_attrs(attrs: &[syn::Attribute]) -> Vec<syn::Attribute> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .cloned()
        .collect()
}

/// The name of the crate the macro is currently expanding in, with `-` already replaced by `_`
/// by cargo.
///
/// `CARGO_CRATE_NAME` is the only environment variable the macros read: proc macros run inside
/// the `rustc` invocation cargo sets up, so it is always present in a cargo build and tells the
/// macro which crate defines the module. That lets the generated wasm parts be gated by a
/// crate-qualified `odra_module` value, so two crates defining a module of the same name do not
/// both compile their entry points into a single wasm.
pub(crate) fn current_crate_name() -> String {
    std::env::var("CARGO_CRATE_NAME").unwrap_or_else(|_| "unknown_crate".to_string())
}

#[cfg(test)]
mod tests;
