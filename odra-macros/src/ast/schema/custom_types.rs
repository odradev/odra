use std::collections::HashSet;

use quote::ToTokens;

use crate::{
    ast::parts_utils::gated_chain,
    ir::ModuleImplIR,
    utils::{attr, ty}
};

/// Emits `impl odra::schema::SchemaCustomTypes for Xxx`: the custom types of every argument
/// and return type of the entry points, each type once, plus those of the events.
pub struct SchemaCustomTypesItem {
    module_ident: syn::Ident,
    /// The argument and return types of every function, in order, with repeats, each with the
    /// `#[cfg]`s of its function.
    types: Vec<(Vec<syn::Attribute>, syn::Type)>
}

impl ToTokens for SchemaCustomTypesItem {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        let module_ident = &self.module_ident;

        let mut tmp = HashSet::<String>::new();
        let mut chain = vec![];
        self.types.iter().for_each(|(cfg_attrs, t)| {
            let schema_types = quote::quote!(<#t as odra::schema::SchemaCustomTypes>::schema_types());
            // A type of a cfg'd function may exist only with the cfg on.
            let v = gated_chain(cfg_attrs, schema_types);
            if tmp.insert(v.to_string()) {
                chain.push(v);
            }
        });

        let item = quote::quote! {
            #[automatically_derived]
            #[cfg(not(target_arch = "wasm32"))]
            impl odra::schema::SchemaCustomTypes for #module_ident {
                fn schema_types() -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>> {
                    odra::prelude::BTreeSet::<Option<odra::schema::casper_contract_schema::CustomType>>::new()
                        .into_iter()
                        #(#chain)*
                        .chain(<Self as odra::schema::SchemaEvents>::custom_types())
                        .collect()
                }
            }
        };

        item.to_tokens(tokens);
    }
}

impl TryFrom<&ModuleImplIR> for SchemaCustomTypesItem {
    type Error = syn::Error;

    fn try_from(ir: &ModuleImplIR) -> Result<Self, Self::Error> {
        Ok(Self {
            module_ident: ir.module_ident(),
            types: ir
                .functions()
                .iter()
                .flat_map(|f| {
                    let mut types = f
                        .args()
                        .iter()
                        .map(|arg| ty::unreferenced_ty(arg.ty()))
                        .collect::<Vec<_>>();
                    if let syn::ReturnType::Type(_, t) = f.return_type() {
                        types.push(*t);
                    };
                    let cfg_attrs = attr::cfg_attrs(f.attributes());
                    types.into_iter().map(move |t| (cfg_attrs.clone(), t))
                })
                .collect()
        })
    }
}

#[cfg(test)]
mod tests;
