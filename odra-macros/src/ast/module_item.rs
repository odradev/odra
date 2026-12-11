use proc_macro2::{Ident, TokenStream};
use quote::{quote, ToTokens};

use crate::{
    ast::parts_utils::UseSuperItem,
    ir::{EnumeratedTypedField, ModuleStructIR},
    utils
};

/// Emits `mod __xxx_module { impl odra::module::Module for Xxx { new, env } }`: `new`
/// instantiates every field as a module component at its index (1-based, in declaration order)
/// and keeps the env. The module only sees the user's scope, so every path is a full one: the
/// user's crate need not import the prelude.
pub struct ModuleModItem {
    mod_ident: Ident,
    module_ident: Ident,
    fields: Vec<EnumeratedTypedField>
}

impl TryFrom<&ModuleStructIR> for ModuleModItem {
    type Error = syn::Error;

    fn try_from(ir: &ModuleStructIR) -> Result<Self, Self::Error> {
        Ok(Self {
            mod_ident: ir.module_mod_ident(),
            module_ident: ir.module_ident(),
            fields: ir.typed_fields().to_vec()
        })
    }
}

impl ToTokens for ModuleModItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self {
            mod_ident,
            module_ident,
            fields
        } = self;
        let use_super = UseSuperItem;
        // The `Module::new` parameter and the hidden field share the name.
        let env = utils::ident::prefixed_env();

        // A field behind `#[cfg]` is instantiated and set behind the same cfg.
        let field_inits = fields.iter().map(|f| {
            let (cfg_attrs, ident) = (&f.cfg_attrs, &f.ident);
            quote!(#(#cfg_attrs)* #ident)
        });
        let instances = fields.iter().map(
            |EnumeratedTypedField {
                 idx,
                 ident,
                 ty,
                 cfg_attrs
             }| {
                quote! {
                    #(#cfg_attrs)*
                    let #ident = <#ty as odra::module::ModuleComponent>::instance(
                        odra::prelude::Rc::clone(&#env),
                        #idx
                    );
                }
            }
        );

        tokens.extend(quote! {
            mod #mod_ident {
                #use_super

                impl odra::module::Module for #module_ident {
                    fn new(#env: odra::prelude::Rc<odra::ContractEnv>) -> Self {
                        #(#instances)*
                        Self {
                            #(#field_inits,)*
                            #env
                        }
                    }

                    fn env(&self) -> odra::prelude::Rc<odra::ContractEnv> {
                        self.#env.clone()
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests;
