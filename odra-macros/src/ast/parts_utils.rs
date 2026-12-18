use quote::{quote, ToTokens};

/// Emits `use odra::prelude::*;`, the first line of every generated module.
#[derive(Default)]
pub struct UsePreludeItem;

impl ToTokens for UsePreludeItem {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        tokens.extend(quote!(
            use odra::prelude::*;
        ));
    }
}

/// Emits `use super::*;`, so a generated module sees the user's module.
#[derive(Default)]
pub struct UseSuperItem;

impl ToTokens for UseSuperItem {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        tokens.extend(quote!(
            use super::*;
        ));
    }
}

/// Wraps an item gated by the `odra_module` cfg in an anonymous const block that allows the
/// `unexpected_cfgs` lint.
///
/// `odra_module` is set (and declared to rustc's check-cfg) by `odra_build::build()`. A crate
/// that uses Odra modules without that build script never sets it, so the gated item is
/// compiled out, but rustc still reports the cfg name as unexpected at the generated use site.
/// A lint attribute on the gated item itself does not silence it - the cfg is evaluated before
/// the item exists - so the item is nested in `const _: () = { .. };`, which keeps it at the same
/// module level (`use super::*` still resolves to the user's module and `#[no_mangle]` symbols
/// are still exported).
pub struct OdraModuleCfgItem<T>(pub(crate) T);

impl<'a, T> TryFrom<&'a crate::ir::ModuleImplIR> for OdraModuleCfgItem<T>
where
    T: TryFrom<&'a crate::ir::ModuleImplIR, Error = syn::Error>
{
    type Error = syn::Error;

    fn try_from(ir: &'a crate::ir::ModuleImplIR) -> Result<Self, Self::Error> {
        T::try_from(ir).map(Self)
    }
}

impl<'a, T> TryFrom<&'a crate::ir::ModuleStructIR> for OdraModuleCfgItem<T>
where
    T: TryFrom<&'a crate::ir::ModuleStructIR, Error = syn::Error>
{
    type Error = syn::Error;

    fn try_from(ir: &'a crate::ir::ModuleStructIR) -> Result<Self, Self::Error> {
        T::try_from(ir).map(Self)
    }
}

impl<T: ToTokens> ToTokens for OdraModuleCfgItem<T> {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        let item = &self.0;
        tokens.extend(quote!(
            #[allow(unexpected_cfgs)]
            const _: () = {
                #item
            };
        ));
    }
}

/// Something generated for one function, behind the function's `#[cfg]` attributes, so that it
/// goes away with the function. Emitted as the attributes then the item, which fits an item, a
/// statement, a match arm and a `vec![..]` element.
pub struct CfgGated<T> {
    cfg_attrs: Vec<syn::Attribute>,
    item: T
}

impl<T> CfgGated<T> {
    pub fn new(func: &crate::ir::FnIR, item: T) -> Self {
        Self {
            cfg_attrs: func.cfg_attrs(),
            item
        }
    }

    /// Generated for no function in particular: never gated.
    pub fn ungated(item: T) -> Self {
        Self {
            cfg_attrs: vec![],
            item
        }
    }

    /// The same gate around another item.
    pub fn map<U>(&self, f: impl FnOnce(&T) -> U) -> CfgGated<U> {
        CfgGated {
            cfg_attrs: self.cfg_attrs.clone(),
            item: f(&self.item)
        }
    }
}

impl<T: ToTokens> ToTokens for CfgGated<T> {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        let cfg_attrs = &self.cfg_attrs;
        let item = &self.item;
        tokens.extend(quote!(#(#cfg_attrs)* #item));
    }
}

/// `.chain(<items>)` in an iterator chain, with `items` read behind `cfg_attrs`: with the cfg off
/// it chains nothing, so a type that exists only with the cfg on is never named. Without cfgs,
/// the plain `.chain(<items>)`.
pub fn gated_chain(
    cfg_attrs: &[syn::Attribute],
    items: proc_macro2::TokenStream
) -> proc_macro2::TokenStream {
    if cfg_attrs.is_empty() {
        return quote!(.chain(#items));
    }
    quote!(.chain({
        let mut items = odra::prelude::vec::Vec::new();
        #(#cfg_attrs)*
        items.extend(#items);
        items
    }))
}
