use proc_macro2::Span;
use syn::{
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    Token
};

use super::errors;

/// The arguments of `#[odra::module(..)]`, each given at most once, in any order.
///
/// ```ignore
/// #[odra::module(
///     name = "MyToken",                // the contract's name, the struct's by default
///     version = "1.0.0",               // the contract's version, the crate's by default
///     events = [Transfer, Approval],   // the events the module emits itself
///     errors = TokenError,             // the error enum the module reverts with
///     factory = on,                    // also generate the factory of the module
///     factory = SomeFactory,           // or: the module is a child of SomeFactory, its code
///                                      // in SomeFactory's wasm
///     factory_of = Child,              // the module is a factory with its own logic, of Child
///     layout = named_key::<u8>("x")    // the storage layout, derived from the fields by default
/// )]
/// ```
#[derive(Default)]
pub struct ModuleConfig {
    pub name: Option<String>,
    pub version: Option<String>,
    pub events: Vec<syn::Type>,
    pub errors: Option<syn::Type>,
    pub factory: bool,
    /// `factory = SomeFactory`: the module is a child of `SomeFactory`, its code built into
    /// the factory's wasm.
    pub factory_parent: Option<syn::Ident>,
    /// `factory_of = Child`: the module is a factory with its own logic deploying `Child`.
    pub factory_of: Option<syn::Path>,
    pub layout: Option<syn::Expr>,
    /// Names and spans of the arguments that were written, in source order.
    given: Vec<(&'static str, Span)>
}

impl ModuleConfig {
    /// The arguments `#[odra::module(..)]` takes, for error messages.
    const ARGS: [&'static str; 7] = [
        "name",
        "version",
        "events",
        "errors",
        "factory",
        "factory_of",
        "layout"
    ];

    /// Where the argument `name` was written, if it was.
    fn span_of(&self, name: &str) -> Option<Span> {
        self.given
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, span)| *span)
    }

    /// The written arguments that only make sense on the module struct, not on its impl block.
    pub fn struct_only_args(&self) -> impl Iterator<Item = &(&'static str, Span)> {
        self.given
            .iter()
            .filter(|(name, _)| *name != "factory" && *name != "factory_of")
    }
}

impl Parse for ModuleConfig {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut config = Self::default();
        while !input.is_empty() {
            let span = input.span();
            let ident = input.fork().parse::<syn::Ident>().ok();
            let arg = ident
                .and_then(|ident| Self::ARGS.into_iter().find(|arg| ident == arg))
                .ok_or_else(|| errors::unknown_module_arg(input, &Self::ARGS))?;
            if config.given.iter().any(|(given, _)| *given == arg) {
                return Err(errors::module_arg_twice(arg, span));
            }
            config.given.push((arg, span));
            input.parse::<syn::Ident>()?;
            input
                .parse::<Token![=]>()
                .map_err(|_| errors::module_arg_bad_value(arg, span))?;
            // A value of the wrong shape is reported in the argument's terms, where syn would
            // say what token it expected.
            let bad_value = |e: syn::Error| errors::module_arg_bad_value(arg, e.span());
            match arg {
                "name" => {
                    config.name = Some(input.parse::<syn::LitStr>().map_err(bad_value)?.value())
                }
                "version" => {
                    config.version = Some(input.parse::<syn::LitStr>().map_err(bad_value)?.value())
                }
                "events" => config.events = parse_events(input).map_err(bad_value)?,
                "errors" => config.errors = Some(input.parse().map_err(bad_value)?),
                "factory" => match parse_factory(input)? {
                    FactoryArg::OnOff(on) => config.factory = on,
                    FactoryArg::Parent(ident) => config.factory_parent = Some(ident)
                },
                "factory_of" => config.factory_of = Some(input.parse().map_err(bad_value)?),
                "layout" => config.layout = Some(input.parse().map_err(bad_value)?),
                _ => unreachable!("`{arg}` comes from `ARGS`")
            }
            let _ = input.parse::<Token![,]>(); // optional comma
        }
        let factory_of_span = config.span_of("factory_of");
        match (&config.factory_parent, factory_of_span) {
            (Some(parent), Some(_)) => return Err(errors::factory_and_child(parent.span())),
            (None, Some(span)) if config.factory => return Err(errors::factory_and_child(span)),
            _ => {}
        }
        Ok(config)
    }
}

/// `[Type, Type, ..]`.
fn parse_events(input: ParseStream) -> syn::Result<Vec<syn::Type>> {
    let content;
    syn::bracketed!(content in input);
    let events = Punctuated::<syn::Type, Token![,]>::parse_terminated(&content)?;
    Ok(events.into_iter().collect())
}

enum FactoryArg {
    OnOff(bool),
    Parent(syn::Ident)
}

/// `on`, `off`, or the ident of the factory the module is a child of.
fn parse_factory(input: ParseStream) -> syn::Result<FactoryArg> {
    let value = input
        .parse::<syn::Ident>()
        .map_err(|e| errors::module_arg_bad_value("factory", e.span()))?;
    match value.to_string().as_str() {
        "on" => Ok(FactoryArg::OnOff(true)),
        "off" => Ok(FactoryArg::OnOff(false)),
        _ => Ok(FactoryArg::Parent(value))
    }
}
