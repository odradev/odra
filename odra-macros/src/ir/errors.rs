//! Every error the macros report to the user, built in one place.
//!
//! A message names the offending token in backticks, says why it is rejected and, when there is
//! an obvious fix, says it after a semicolon. The span is the smallest token that is wrong: the
//! argument pattern, not the function; the attribute, not the item it sits on.
//!
//! Detection stays where the input is inspected; only the wording lives here, so the messages are
//! reviewed together and the module and factory paths report the same mistake the same way.

use super::function::{FnIR, HostRefVersion};
use proc_macro2::{Span, TokenStream};
use quote::ToTokens;
use syn::spanned::Spanned;

/// Collects every item, or every error that occurred, combined into one.
///
/// A `collect::<syn::Result<Vec<_>>>()` stops at the first error; this reports all of them in one
/// build, so the user fixes all the reserved names of an impl at once.
pub fn collect_all<T, I>(results: I) -> syn::Result<Vec<T>>
where
    I: IntoIterator<Item = syn::Result<T>>
{
    let mut items = Vec::new();
    let mut error: Option<syn::Error> = None;
    for result in results {
        match result {
            Ok(item) => items.push(item),
            Err(e) => match error.as_mut() {
                Some(error) => error.combine(e),
                None => error = Some(e)
            }
        }
    }
    match error {
        Some(error) => Err(error),
        None => Ok(items)
    }
}

/// Runs every check and reports all the errors as one.
pub fn check_all<I>(checks: I) -> syn::Result<()>
where
    I: IntoIterator<Item = syn::Result<()>>
{
    collect_all(checks).map(|_| ())
}

/// Both values when both succeed; otherwise the errors of both, the first one's first.
pub fn both<A, B>(a: syn::Result<A>, b: syn::Result<B>) -> syn::Result<(A, B)> {
    match (a, b) {
        (Ok(a), Ok(b)) => Ok((a, b)),
        (Err(mut error), Err(other)) => {
            error.combine(other);
            Err(error)
        }
        (Err(error), Ok(_)) | (Ok(_), Err(error)) => Err(error)
    }
}

// --- What the attribute macro is applied to -------------------------------------------------

/// `#[odra::module]` on something that is neither a struct nor an impl block.
pub fn module_on_other_item(item: &syn::Item) -> syn::Error {
    if let syn::Item::Trait(item) = item {
        return syn::Error::new(
            item.ident.span(),
            "`#[odra::module]` goes on the module struct and on its impl blocks, not on a trait; \
             implement the trait with `#[odra::module] impl Trait for Module { .. }`, or describe \
             a contract without source with `#[odra::external_contract]`"
        );
    }
    syn::Error::new(
        item_ident_span(item),
        format!(
            "`#[odra::module]` goes on the module struct and on its impl blocks; this is {}",
            item_kind(item)
        )
    )
}

/// `#[odra::factory]` on something that is neither a struct nor an impl block.
pub fn factory_on_other_item(item: &syn::Item) -> syn::Error {
    syn::Error::new(
        item_ident_span(item),
        format!(
            "`#[odra::factory]` goes on the factory struct and on its impl block; this is {}",
            item_kind(item)
        )
    )
}

/// Generic parameters on an item the macros generate one concrete type for.
pub fn generics_not_supported(generics: &syn::Generics, what: &str) -> syn::Error {
    syn::Error::new_spanned(
        generics,
        format!("{what} has no generic parameters: the generated code is for one concrete type")
    )
}

/// A `where` clause on an item the macros generate one concrete type for.
pub fn where_clause_not_supported(where_clause: &syn::WhereClause, what: &str) -> syn::Error {
    syn::Error::new_spanned(
        where_clause,
        format!("{what} has no `where` clause: the generated code is for one concrete type")
    )
}

/// `#[odra(..)]` on something that is not a function of a module impl: a field, the struct, the
/// impl block, an associated item.
pub fn odra_attr_misplaced(attr: &syn::Attribute, on: &str) -> syn::Error {
    syn::Error::new_spanned(
        attr,
        format!("`#[odra(..)]` goes on an entry point function of the module impl, not on {on}")
    )
}

/// `#[odra::odra_type]` or `#[odra::odra_error]` on something that is neither a struct nor an
/// enum.
pub fn type_on_other_item(item: &syn::Item) -> syn::Error {
    syn::Error::new(
        item_ident_span(item),
        format!(
            "`#[odra::odra_type]` and `#[odra::odra_error]` go on a struct or an enum; this is {}",
            item_kind(item)
        )
    )
}

/// `#[odra::odra_error]` on a struct.
pub fn error_on_struct(item: &syn::Item) -> syn::Error {
    syn::Error::new(
        item_ident_span(item),
        "`#[odra::odra_error]` goes on an enum, one variant per error; this is a struct"
    )
}

/// An error enum variant carrying data: `Overflow(u32)` or `Overflow { by: u32 }`.
pub fn error_variant_with_data(ident: &syn::Ident, span: Span) -> syn::Error {
    syn::Error::new(
        span,
        format!(
            "`{ident}` carries data; an error variant is a bare name, as an error is only its code"
        )
    )
}

/// `#[odra::external_contract]` on an impl block.
pub fn external_contract_on_impl(item: &syn::ItemImpl) -> syn::Error {
    syn::Error::new_spanned(
        item.impl_token,
        "`#[odra::external_contract]` goes on a trait describing the contract's entry points, \
         not on an impl block"
    )
}

/// `#[odra::external_contract]` on something that is neither a trait nor an impl block.
pub fn external_contract_on_other_item(item: &syn::Item) -> syn::Error {
    syn::Error::new(
        item_ident_span(item),
        format!(
            "`#[odra::external_contract]` goes on a trait describing the contract's entry points; \
             this is {}",
            item_kind(item)
        )
    )
}

/// `#[derive(IntoRuntimeArgs)]` on an enum or a union.
pub fn runtime_args_on_non_struct(item: &syn::DeriveInput) -> syn::Error {
    syn::Error::new(
        item.ident.span(),
        "`#[derive(IntoRuntimeArgs)]` goes on a struct with named fields, one field per \
         argument; this is not a struct"
    )
}

/// `#[derive(IntoRuntimeArgs)]` on a tuple struct.
pub fn runtime_args_on_unnamed_fields(fields: &syn::Fields) -> syn::Error {
    syn::Error::new_spanned(
        fields,
        "`#[derive(IntoRuntimeArgs)]` needs named fields, as a field's name is the argument's \
         name; write `struct Args { name: Type }`"
    )
}

/// `#[odra::external_contract(..)]` with arguments.
pub fn external_contract_with_args(attr: &TokenStream) -> syn::Error {
    syn::Error::new_spanned(attr, "`#[odra::external_contract]` takes no arguments")
}

/// A supertrait on an external contract trait: `trait Token: Clone`.
pub fn external_contract_supertrait(bound: &syn::TypeParamBound) -> syn::Error {
    syn::Error::new_spanned(
        bound,
        "an external contract trait has no supertraits: the generated refs implement this trait \
         only; drop the bound"
    )
}

/// An associated type or const in an external contract trait.
pub fn external_contract_assoc_item(item: &syn::TraitItem, kind: &str) -> syn::Error {
    syn::Error::new_spanned(
        item,
        format!(
            "an associated {kind} is not allowed in an external contract trait, which lists the \
             contract's entry points; remove it"
        )
    )
}

/// `pub fn` in an external contract trait.
pub fn trait_fn_with_visibility(vis: &syn::Visibility) -> syn::Error {
    syn::Error::new_spanned(
        vis,
        "a trait function is written without `pub`: it is as public as the trait"
    )
}

/// A function with a body in an external contract trait.
pub fn external_contract_fn_with_body(block: &syn::Block, fn_name: &str) -> syn::Error {
    syn::Error::new_spanned(
        block,
        format!(
            "`{fn_name}` has a body; a function of an external contract is a signature, as the \
             call is forwarded to the contract: end it with `;`"
        )
    )
}

// --- #[odra::ref_helpers] ----------------------------------------------------------------------

pub fn ref_helpers_with_args(attr: &TokenStream) -> syn::Error {
    syn::Error::new_spanned(attr, "`#[odra::ref_helpers]` takes no arguments")
}

pub fn ref_helpers_on_non_impl(item: &syn::Item) -> syn::Error {
    syn::Error::new(
        item_ident_span(item),
        "`#[odra::ref_helpers]` goes on an inherent impl block named after a module or an \
         external contract; this is not an impl block"
    )
}

pub fn ref_helpers_on_trait_impl(trait_path: &syn::Path) -> syn::Error {
    syn::Error::new_spanned(
        trait_path,
        "`#[odra::ref_helpers]` goes on an inherent impl block, not a trait impl; drop the trait"
    )
}

pub fn ref_helpers_with_generics(generics: &syn::Generics) -> syn::Error {
    syn::Error::new_spanned(
        generics,
        "`#[odra::ref_helpers]` does not support generics on the impl block"
    )
}

pub fn ref_helpers_on_non_path(self_ty: &syn::Type) -> syn::Error {
    syn::Error::new_spanned(
        self_ty,
        "`#[odra::ref_helpers]` expects the name of a module or of an external contract here"
    )
}

pub fn ref_helpers_with_generic_args(args: &syn::PathArguments) -> syn::Error {
    syn::Error::new_spanned(
        args,
        "`#[odra::ref_helpers]` does not support generic arguments on the module name"
    )
}

// --- #[odra::module(..)] arguments -------------------------------------------------------------

/// A `#[odra::module(..)]` argument that only the struct takes, given on the impl block.
pub fn module_arg_on_impl(name: &str, span: Span) -> syn::Error {
    syn::Error::new(
        span,
        format!(
            "`{name}` is not allowed on an impl block; put it on the module struct: \
             `#[odra::module({name} = ...)] pub struct ...`"
        )
    )
}

/// A `#[odra::module(..)]` argument without its `= value`, or with a value of the wrong shape.
pub fn module_arg_bad_value(name: &str, span: Span) -> syn::Error {
    let (what, example) = match name {
        "name" => ("a string", "name = \"MyToken\""),
        "version" => ("a string", "version = \"1.0.0\""),
        "events" => ("a list of event types", "events = [Transfer, Approval]"),
        "errors" => ("the error enum", "errors = TokenError"),
        "factory" => ("`on` or `off`", "factory = on"),
        "layout" => ("a layout expression", "layout = named_key::<u8>(\"value\")"),
        _ => ("a value", "name = value")
    };
    syn::Error::new(span, format!("`{name}` takes {what}; write `{example}`"))
}

/// A module that is both a factory's child (`factory = SomeFactory`) and a factory
/// (`factory = on` or `factory_of = Child`).
pub fn factory_and_child(span: Span) -> syn::Error {
    syn::Error::new(
        span,
        "a module is a factory (`factory = on` or `factory_of = Child`) or the child of one \
         (`factory = SomeFactory`), not both"
    )
}

/// A `#[odra::module(..)]` argument given twice.
pub fn module_arg_twice(name: &str, span: Span) -> syn::Error {
    syn::Error::new(
        span,
        format!("`{name}` is given twice; a `#[odra::module(..)]` argument is given at most once")
    )
}

/// Something in `#[odra::module(..)]` that is not one of its arguments.
pub fn unknown_module_arg(input: syn::parse::ParseStream, expected: &[&str]) -> syn::Error {
    let found = input
        .fork()
        .parse::<TokenStream>()
        .ok()
        .and_then(|rest| rest.into_iter().next().map(|t| t.to_string()));
    let found = found.unwrap_or_default();
    input.error(format!(
        "`{found}` is not a `#[odra::module(..)]` argument; expected one of: {}",
        expected.join(", ")
    ))
}

// --- #[odra(..)] on functions ------------------------------------------------------------------

pub fn odra_attr_malformed(attr: &syn::Attribute, expected: &str) -> syn::Error {
    syn::Error::new_spanned(
        attr,
        format!("malformed odra attribute, expected `#[odra(..)]` with one or more of: {expected}")
    )
}

pub fn odra_attr_empty(attr: &syn::Attribute, expected: &str) -> syn::Error {
    syn::Error::new_spanned(
        attr,
        format!("empty odra attribute, expected one or more of: {expected}")
    )
}

pub fn odra_attr_duplicate(meta: &syn::Meta, name: &str) -> syn::Error {
    syn::Error::new_spanned(meta, format!("duplicate odra attribute `{name}`"))
}

pub fn odra_attr_unknown(meta: &syn::Meta, name: &str, expected: &str) -> syn::Error {
    syn::Error::new_spanned(
        meta,
        format!("unknown odra attribute `{name}`, expected one of: {expected}")
    )
}

pub fn odra_attr_with_value(meta: &syn::Meta, name: &str) -> syn::Error {
    syn::Error::new_spanned(meta, format!("odra attribute `{name}` takes no value"))
}

/// An `#[odra(..)]` attribute on `init` or `upgrade`, whose entry points ignore it.
pub fn odra_attr_on_special_fn(attr: &syn::Attribute, arg: &str, fn_name: &str) -> syn::Error {
    let reason = match arg {
        "payable" => format!(
            "`{fn_name}` cannot receive attached tokens - there is no way to attach CSPR to it. \
             Use a separate payable entrypoint instead"
        ),
        _ => format!("it is not applied when generating the `{fn_name}` entrypoint")
    };
    syn::Error::new_spanned(
        attr,
        format!("`#[odra({arg})]` is not allowed on `{fn_name}`: {reason}")
    )
}

/// `#[cfg(..)]` on `init` or `upgrade`, which every build of the contract must have the same way.
pub fn cfg_on_special_fn(attr: &syn::Attribute, fn_name: &str) -> syn::Error {
    syn::Error::new_spanned(
        attr,
        format!(
            "`#[cfg(..)]` is not allowed on `{fn_name}`: `{fn_name}` defines how the contract is \
             installed, which cannot depend on a cfg; put the cfg on the module or inside `{fn_name}`"
        )
    )
}

/// An `#[odra(..)]` attribute on a function that is not an entry point, where it does nothing.
pub fn odra_attr_on_private_fn(attr: &syn::Attribute, arg: &str, fn_name: &str) -> syn::Error {
    let reason = match arg {
        "payable" => "only an entry point can receive attached tokens",
        "non_reentrant" => "only entry points are guarded against reentrancy",
        "offchain" => "an offchain function is called from the host, as an entry point is",
        _ => "it applies to entry points only"
    };
    syn::Error::new_spanned(
        attr,
        format!(
            "`#[odra({arg})]` has no effect on `{fn_name}`, which is not an entry point: \
             {reason}; make the function `pub` or remove the attribute"
        )
    )
}

/// Why `#[odra(offchain)]` does not fit the function it is on.
pub enum OffchainMisuse {
    InTraitImpl,
    InFactory,
    InExternalContract,
    MutReceiver,
    PayableOrNonReentrant,
    NoReceiver
}

/// `#[odra(offchain)]` on a function it does not fit.
pub fn offchain_misuse<T: ToTokens>(spanned: T, fn_name: &str, why: OffchainMisuse) -> syn::Error {
    let reason = match why {
        OffchainMisuse::InTraitImpl => {
            "a trait impl cannot have offchain functions: the trait is also implemented by the \
             ContractRef, where an offchain function has no meaning. Move it to a plain `impl` \
             block of the module"
        }
        OffchainMisuse::InFactory => "offchain functions are not supported in a factory module",
        OffchainMisuse::InExternalContract => {
            "an external contract has no offchain functions: there is no module to run them on"
        }
        OffchainMisuse::MutReceiver => {
            "an offchain function runs on the host and cannot change the state: take `&self`"
        }
        OffchainMisuse::PayableOrNonReentrant => {
            "an offchain function is never called on chain, so `payable` and `non_reentrant` do \
             not apply to it"
        }
        OffchainMisuse::NoReceiver => {
            "an offchain function reads the contract's state: take `&self`"
        }
    };
    syn::Error::new_spanned(
        spanned,
        format!("`#[odra(offchain)]` on `{fn_name}`: {reason}")
    )
}

// --- Entry points --------------------------------------------------------------------------------

/// An entry point named like a function of the generated refs or factories.
pub fn reserved_fn_name(name: &syn::Ident) -> syn::Error {
    syn::Error::new_spanned(
        name,
        format!("`{name}` is a reserved entry point name; rename the function")
    )
}

/// An entry point argument named like a parameter every call carries.
pub fn reserved_arg_name(name: &syn::Ident) -> syn::Error {
    syn::Error::new_spanned(
        name,
        format!("`{name}` is a reserved argument name; rename the argument")
    )
}

/// A payable entry point argument named like the CSPR attached to the call.
pub fn reserved_payable_arg_name(name: &syn::Ident) -> syn::Error {
    syn::Error::new_spanned(
        name,
        format!(
            "`{name}` is a reserved argument name in a payable entry point: the attached CSPR is \
             not an argument, it goes with `with_tokens` (CLI: `--attached_value`); rename the argument"
        )
    )
}

/// An entry point argument that is not `name: Type`, such as a pattern or `self` where a typed
/// argument is expected.
pub fn arg_without_name(arg: &syn::FnArg) -> syn::Error {
    let (spanned, found) = match arg {
        syn::FnArg::Typed(pat_type) => (
            pat_type.pat.to_token_stream(),
            pat_type.pat.to_token_stream().to_string()
        ),
        syn::FnArg::Receiver(receiver) => (receiver.to_token_stream(), "self".to_string())
    };
    syn::Error::new_spanned(
        spanned,
        format!(
            "`{found}` is not an argument name; an entry point argument is written `name: Type`"
        )
    )
}

/// An entry point with generic parameters: `fn set<T: Into<u32>>(&mut self, value: T)`.
pub fn fn_with_generics(generics: &syn::Generics, fn_name: &str) -> syn::Error {
    syn::Error::new_spanned(
        generics,
        format!(
            "`{fn_name}` has generic parameters; an entry point has none, as each argument is \
             read from the call as one concrete type"
        )
    )
}

/// An entry point with a qualifier: `async fn`, `unsafe fn`, `extern "C" fn`.
pub fn fn_with_qualifier<T: ToTokens>(qualifier: T, name: &str, fn_name: &str) -> syn::Error {
    syn::Error::new_spanned(
        qualifier,
        format!("`{name}` is not allowed on `{fn_name}`: an entry point is a plain `fn`, called by the host")
    )
}

/// An entry point without `self`: `pub fn total() -> u32`.
pub fn fn_without_receiver(name: &syn::Ident) -> syn::Error {
    syn::Error::new_spanned(
        name,
        format!("`{name}` takes no `self`; an entry point is called on the contract: take `&self` or `&mut self`")
    )
}

/// An entry point taking `self` by value, or `self: Box<Self>`.
pub fn receiver_not_a_reference(receiver: &syn::Receiver) -> syn::Error {
    syn::Error::new_spanned(
        receiver,
        "`self` is taken by value; an entry point takes `&self` or `&mut self`"
    )
}

/// An `impl Trait` argument: `value: impl Into<u32>`.
pub fn arg_impl_trait(ty: &syn::Type) -> syn::Error {
    syn::Error::new_spanned(
        ty,
        "`impl Trait` is not an argument type; an entry point argument is one concrete type"
    )
}

/// `Self` in an external contract's argument or return type.
pub fn self_in_external_contract(ty: &syn::Type) -> syn::Error {
    syn::Error::new_spanned(
        ty,
        "`Self` is not an argument or return type of an external contract: in the generated \
         contract refs it would be the ref; name the type instead"
    )
}

/// A `&mut T` argument.
pub fn arg_mut_ref(ty: &syn::TypeReference) -> syn::Error {
    let inner = ty.elem.to_token_stream();
    syn::Error::new_spanned(
        ty,
        format!(
            "`&mut` is not an argument type; an entry point reads its arguments from the call: \
             take `{inner}` or `&{inner}`"
        )
    )
}

/// A `&str` argument.
pub fn arg_str_ref(ty: &syn::TypeReference) -> syn::Error {
    syn::Error::new_spanned(ty, "`&str` is not an argument type; take `String`")
}

/// Two functions of one impl with the same name: one written and one delegated, or two
/// delegated ones.
pub fn fn_defined_twice(name: &syn::Ident) -> syn::Error {
    syn::Error::new_spanned(
        name,
        format!("`{name}` is defined twice in this impl; an entry point is defined once")
    )
}

/// An entry point named like a host ref function generated for another one: `try_transfer`
/// next to `transfer`. Reported on the function whose name is taken.
pub fn fn_name_taken_by_host_ref(
    taken: &FnIR,
    generated_for: &FnIR,
    version: HostRefVersion
) -> syn::Error {
    let name = taken.name();
    let other = generated_for.name();
    let why = match version {
        HostRefVersion::NoRet | HostRefVersion::TryNoRet => {
            format!(" (`{other}` takes `&mut self` and returns a value)")
        }
        _ => String::new()
    };
    syn::Error::new_spanned(
        &name,
        format!(
            "`{name}` is the name of {} of `{other}` the host ref generates{why}; rename one of the functions",
            version.describe()
        )
    )
}

/// Two entry points whose generated host ref functions have the same name: `try_swap` and
/// `swap_no_ret` both get `try_swap_no_ret`. Reported on the later of the two.
pub fn host_ref_names_clash(
    name: &syn::Ident,
    first: (&FnIR, HostRefVersion),
    second: (&FnIR, HostRefVersion)
) -> syn::Error {
    let (first, first_version) = first;
    let (second, second_version) = second;
    syn::Error::new_spanned(
        second.name(),
        format!(
            "the host ref generates `{name}` twice: as {} of `{}` and as {} of `{}`; rename one of the functions",
            first_version.describe(),
            first.name(),
            second_version.describe(),
            second.name()
        )
    )
}

/// A macro other than `delegate!` in a module impl.
pub fn macro_in_impl(mac: &syn::Macro) -> syn::Error {
    let name = mac.path.to_token_stream().to_string().replace(' ', "");
    syn::Error::new_spanned(
        &mac.path,
        format!("`{name}!` is not allowed in a module impl; only `delegate!` is")
    )
}

// --- delegate! -----------------------------------------------------------------------------------

/// Something other than `to` where a `to self.<field> { .. }` block starts.
pub fn delegate_expected_to(input: syn::parse::ParseStream) -> syn::Error {
    input.error(
        "expected `to`; a `delegate!` block is `to self.<field> { fn name(&self, ..) -> Ret; .. }`"
    )
}

/// A target that is not `self.<field>`: `to owned { .. }`, `to self.a.b { .. }`.
pub fn delegate_target_not_self_field(input: syn::parse::ParseStream) -> syn::Error {
    input.error("a `delegate!` block forwards to a field of the module; write `to self.<field>`")
}

/// `pub fn` in a `delegate!` block.
pub fn delegate_fn_with_visibility(vis: &syn::Visibility) -> syn::Error {
    syn::Error::new_spanned(
        vis,
        "a delegated function is written without `pub`, like a trait method; the generated \
         entry point is public"
    )
}

/// A delegated function with a body.
pub fn delegate_fn_with_body(block: &syn::Block, field: &syn::Member, fn_name: &str) -> syn::Error {
    let field = field.to_token_stream();
    syn::Error::new_spanned(
        block,
        format!(
            "a delegated function has no body: the generated one calls `self.{field}.{fn_name}(..)`; \
             end the signature with `;`"
        )
    )
}

// --- Structs and enums ---------------------------------------------------------------------------

/// A module struct with unnamed fields: `struct Contract(Var<u32>);`.
pub fn module_fields_unnamed(fields: &syn::Fields) -> syn::Error {
    syn::Error::new_spanned(
        fields,
        "a module's fields are named, as a field's name is its storage key; write \
         `struct Contract { value: Var<u32> }`"
    )
}

/// A module struct with more fields than the storage index holds.
pub fn module_too_many_fields(fields: &syn::Fields, max: usize) -> syn::Error {
    syn::Error::new_spanned(
        fields,
        format!(
            "a module has at most {max} fields, this one has {}; group some in a submodule",
            fields.len()
        )
    )
}

/// An `#[odra::odra_type]` tuple struct: `struct Point(u32, u32);`.
/// `#[cfg(..)]` on a field of a tuple variant of an Odra type.
pub fn cfg_on_tuple_field(attr: &syn::Attribute) -> syn::Error {
    syn::Error::new_spanned(
        attr,
        "`#[cfg(..)]` is not allowed on a field of a tuple variant: its fields are read and \
         written by position; use named fields (`Variant { a: u32 }`) to put a field behind a cfg"
    )
}

pub fn type_fields_unnamed(fields: &syn::Fields) -> syn::Error {
    syn::Error::new_spanned(
        fields,
        "an Odra type's fields are named, as the name is part of its schema; write \
         `struct Point { x: u32, y: u32 }`"
    )
}

/// `#[odra::event]` on something that is not a struct.
pub fn event_on_other_item(item: &syn::Item) -> syn::Error {
    syn::Error::new(
        item_ident_span(item),
        format!(
            "`#[odra::event]` goes on a struct with named fields, one per event field; this is {}",
            item_kind(item)
        )
    )
}

/// `#[odra::event]` on a tuple or unit struct.
pub fn event_fields_unnamed(fields: &syn::Fields) -> syn::Error {
    syn::Error::new_spanned(
        fields,
        "an event's fields are named, as the name is part of its schema; write \
         `struct Transfer { from: Address, to: Address }`"
    )
}

/// An enum discriminant that is not a `u16` literal: `A = -1`, `A = 70000`, `A = 1 + 1`.
pub fn discriminant_not_u16(discriminant: &syn::Expr) -> syn::Error {
    syn::Error::new_spanned(
        discriminant,
        "a discriminant is an integer literal from 0 to 65535, as an error code is a `u16`"
    )
}

/// The largest code of an `#[odra::odra_error]` variant: from 64535 (`ExecutionError::MaxUserError`)
/// up, the codes are Odra's own errors.
pub const MAX_USER_ERROR_CODE: u16 = 64_534;

/// An `#[odra::odra_error]` variant whose code, written or implied, is one of Odra's (#835).
pub fn error_code_too_high(ident: &syn::Ident, code: u16, span: Span) -> syn::Error {
    syn::Error::new(
        span,
        format!(
            "`{ident}` has code {code}; an error code is from 0 to {MAX_USER_ERROR_CODE}, as Odra \
             uses the codes above for its own errors"
        )
    )
}

/// A variant of an `#[odra::odra_type]` unit enum whose code does not fit the byte the enum is
/// serialized to: `A = 300`, or `B` after `A = 255`.
pub fn unit_enum_code_not_u8(variant: &syn::Ident, code: u16, span: Span) -> syn::Error {
    syn::Error::new(
        span,
        format!(
            "an Odra unit enum is serialized as one byte, so its discriminants are from 0 to 255; \
             `{variant}` is {code}"
        )
    )
}

/// An `impl` whose self type is not a plain path, such as `impl (A, B)` or `impl &X`.
pub fn impl_self_type_not_a_path(self_ty: &syn::Type) -> syn::Error {
    syn::Error::new_spanned(
        self_ty,
        "an Odra impl block is for a named module: `impl Contract { .. }`"
    )
}

// --- Spans -------------------------------------------------------------------------------------

/// "an enum", "a function", ... for a message that says what the macro was put on.
fn item_kind(item: &syn::Item) -> &'static str {
    match item {
        syn::Item::Const(_) => "a const",
        syn::Item::Enum(_) => "an enum",
        syn::Item::ExternCrate(_) => "an extern crate",
        syn::Item::Fn(_) => "a function",
        syn::Item::ForeignMod(_) => "an extern block",
        syn::Item::Impl(_) => "an impl block",
        syn::Item::Macro(_) => "a macro call",
        syn::Item::Mod(_) => "a module",
        syn::Item::Static(_) => "a static",
        syn::Item::Struct(_) => "a struct",
        syn::Item::Trait(_) => "a trait",
        syn::Item::TraitAlias(_) => "a trait alias",
        syn::Item::Type(_) => "a type alias",
        syn::Item::Union(_) => "a union",
        syn::Item::Use(_) => "a use declaration",
        _ => "something else"
    }
}

/// The span of the item's name, so the error points at `enum Contract` rather than underlining
/// the whole body.
fn item_ident_span(item: &syn::Item) -> Span {
    match item {
        syn::Item::Const(i) => i.ident.span(),
        syn::Item::Enum(i) => i.ident.span(),
        syn::Item::Fn(i) => i.sig.ident.span(),
        syn::Item::Mod(i) => i.ident.span(),
        syn::Item::Static(i) => i.ident.span(),
        syn::Item::Struct(i) => i.ident.span(),
        syn::Item::Trait(i) => i.ident.span(),
        syn::Item::Type(i) => i.ident.span(),
        syn::Item::Union(i) => i.ident.span(),
        syn::Item::Impl(i) => i.self_ty.span(),
        other => other.span()
    }
}
