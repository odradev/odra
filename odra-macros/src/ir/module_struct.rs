use std::collections::BTreeMap;

use proc_macro2::Ident;

use super::config::ModuleConfig;
use super::{errors, generated_mod_ident};
use crate::utils;

/// A module has at most this many fields: the storage index of a field is a `u8`.
const MAX_FIELDS: usize = 255;

/// The struct `#[odra::module(..)]` is applied to, with the macro's arguments. Its fields are
/// named, or there are none, and there are at most [MAX_FIELDS] of them.
pub struct ModuleStructIR {
    code: syn::ItemStruct,
    config: ModuleConfig,
    fields: Vec<EnumeratedTypedField>
}

/// The IR from the macro's token streams, for the test mocks.
#[cfg(test)]
impl TryFrom<(&proc_macro2::TokenStream, &proc_macro2::TokenStream)> for ModuleStructIR {
    type Error = syn::Error;

    fn try_from(
        (attr, item): (&proc_macro2::TokenStream, &proc_macro2::TokenStream)
    ) -> Result<Self, Self::Error> {
        Self::try_new(attr, syn::parse2(item.clone())?)
    }
}

impl ModuleStructIR {
    /// The IR of the struct, with `attr` the arguments of the macro.
    pub fn try_new(attr: &proc_macro2::TokenStream, code: syn::ItemStruct) -> syn::Result<Self> {
        let config = syn::parse2::<ModuleConfig>(attr.clone())?;
        Self::validate_shape(&code)?;
        if code.fields.len() > MAX_FIELDS {
            return Err(errors::module_too_many_fields(&code.fields, MAX_FIELDS));
        }
        let fields = match &code.fields {
            fields if fields.is_empty() => Vec::new(),
            syn::Fields::Named(named) => named
                .named
                .iter()
                .enumerate()
                .map(|(idx, f)| EnumeratedTypedField {
                    idx: idx as u8 + 1,
                    // The field is named: the fields are.
                    ident: f.ident.clone().unwrap_or_else(|| unreachable!()),
                    ty: f.ty.clone(),
                    cfg_attrs: utils::attr::cfg_attrs(&f.attrs)
                })
                .collect(),
            fields => return Err(errors::module_fields_unnamed(fields))
        };
        Ok(Self {
            code,
            config,
            fields
        })
    }

    /// The struct is one concrete type, and `#[odra(..)]` is not an attribute of it nor of its
    /// fields.
    fn validate_shape(code: &syn::ItemStruct) -> syn::Result<()> {
        let generics = (!code.generics.params.is_empty())
            .then(|| errors::generics_not_supported(&code.generics, "a module"));
        let where_clause = code
            .generics
            .where_clause
            .as_ref()
            .map(|w| errors::where_clause_not_supported(w, "a module"));
        let on_struct = code
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("odra"))
            .map(|attr| errors::odra_attr_misplaced(attr, "the module struct"));
        let on_fields = code
            .fields
            .iter()
            .flat_map(|field| field.attrs.iter())
            .filter(|attr| attr.path().is_ident("odra"))
            .map(|attr| errors::odra_attr_misplaced(attr, "a field"));
        errors::check_all(
            generics
                .into_iter()
                .chain(where_clause)
                .chain(on_struct)
                .chain(on_fields)
                .map(Err)
        )
    }

    pub fn self_code(&self) -> &syn::ItemStruct {
        &self.code
    }

    pub fn module_ident(&self) -> syn::Ident {
        self.code.ident.clone()
    }

    pub fn factory_module_ident(&self) -> syn::Ident {
        let module_ident = self.module_ident();
        Ident::new(&format!("{}Factory", module_ident), module_ident.span())
    }

    pub fn module_mod_ident(&self) -> Ident {
        generated_mod_ident(&self.code.ident, "module")
    }

    pub fn contract_schema_mod_ident(&self) -> Ident {
        generated_mod_ident(&self.code.ident, "contract_schema")
    }

    /// The fields in declaration order, each with its storage index.
    pub fn typed_fields(&self) -> &[EnumeratedTypedField] {
        &self.fields
    }

    /// The types of the fields with the fields' `#[cfg]`s, each pair once, ordered by their
    /// spelling so the generated code is stable.
    pub fn unique_fields_ty(&self) -> Vec<(Vec<syn::Attribute>, syn::Type)> {
        self.fields
            .iter()
            .map(|f| {
                let (cfg_attrs, ty) = (&f.cfg_attrs, &f.ty);
                let key = quote::quote!(#(#cfg_attrs)* #ty).to_string();
                (key, (f.cfg_attrs.clone(), f.ty.clone()))
            })
            .collect::<BTreeMap<_, _>>()
            .into_values()
            .collect()
    }

    /// The types of `events = [..]`.
    pub fn events(&self) -> Vec<syn::Type> {
        self.config.events.clone()
    }

    /// The type of `errors = ..`.
    pub fn errors(&self) -> Option<syn::Type> {
        self.config.errors.clone()
    }

    /// The expression of `layout = ..`.
    pub fn storage_layout(&self) -> Option<syn::Expr> {
        self.config.layout.clone()
    }

    /// `factory = on`.
    pub fn is_factory(&self) -> bool {
        self.config.factory
    }

    /// `factory = SomeFactory`: the factory the module is a child of.
    pub fn factory_parent(&self) -> Option<syn::Ident> {
        self.config.factory_parent.clone()
    }

    /// `factory_of = Child`: the child type of a factory with its own logic.
    pub fn factory_of(&self) -> Option<syn::Path> {
        self.config.factory_of.clone()
    }

    /// The `name = ".."`, when given.
    pub fn contract_name(&self) -> Option<String> {
        self.config.name.clone()
    }

    /// The `version = ".."`, when given.
    pub fn contract_version(&self) -> Option<String> {
        self.config.version.clone()
    }
}

/// A field of the module struct with its 1-based position, which is its storage index. A field
/// behind `#[cfg]` keeps its index, so the fields after it do not move with the cfg.
#[derive(Clone)]
pub struct EnumeratedTypedField {
    pub idx: u8,
    pub ident: syn::Ident,
    pub ty: syn::Type,
    /// The field's `#[cfg]`s, copied onto everything generated for it.
    pub cfg_attrs: Vec<syn::Attribute>
}
