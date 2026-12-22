use quote::ToTokens;

#[test]
fn odra_module_accepts_the_bare_and_the_crate_qualified_name() {
    let attr = super::odra_module_of_crate("odra_modules", "Erc20");
    assert_eq!(
        attr.to_token_stream().to_string(),
        quote::quote!(#[cfg(any(odra_module = "Erc20", odra_module = "odra_modules::Erc20"))])
            .to_string()
    );
}

#[test]
fn current_crate_name_falls_back_when_the_env_var_is_missing() {
    // `CARGO_CRATE_NAME` is set by cargo for every rustc invocation, but not for a plain
    // test binary run, so the fallback is what the expansion tests observe.
    assert_eq!(super::current_crate_name(), "unknown_crate");
}

#[test]
fn wasm_export_is_the_plain_name_or_the_crate_qualified_split_name() {
    let attrs = super::wasm_export_of_crate("odra_modules", "Erc20", "transfer");
    assert_eq!(
        quote::quote!(#(#attrs)*).to_string(),
        quote::quote!(
            #[cfg_attr(not(odra_split_build), no_mangle)]
            #[cfg_attr(odra_split_build, export_name = "__odra__odra_modules::Erc20__transfer")]
        )
        .to_string()
    );
}

#[test]
fn schema_export_is_the_plain_name_or_the_crate_qualified_split_name() {
    let attrs = super::host_export_of_crate("odra_modules", "schema", "Erc20");
    assert_eq!(
        quote::quote!(#(#attrs)*).to_string(),
        quote::quote!(
            #[cfg_attr(not(odra_split_build), no_mangle)]
            #[cfg_attr(odra_split_build, export_name = "__odra_schema__odra_modules::Erc20")]
        )
        .to_string()
    );
}
