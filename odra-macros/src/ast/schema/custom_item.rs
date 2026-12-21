use crate::{
    ast::parts_utils::gated_chain,
    ir::{TypeField, TypeIR, TypeKind, VariantIR},
    utils
};
use quote::ToTokens;
use syn::Fields;

/// Emits the schema impls of an `#[odra::odra_type]`: `SchemaCustomTypes` (the type itself as a
/// custom struct or enum, the structs of its named-field variants, and the custom types of its
/// fields, or of its variants' fields), `NamedCLTyped` (its name) and the `SchemaCustomElement` marker.
pub struct SchemaCustomTypeItem {
    ty_ident: syn::Ident,
    kind: TypeKind
}

impl ToTokens for SchemaCustomTypeItem {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        let name = &self.ty_ident.to_string();
        let ident = &self.ty_ident;

        let custom_item = match &self.kind {
            TypeKind::UnitEnum { variants } => custom_enum(name, variants),
            TypeKind::Enum { variants } => custom_complex_enum(name, variants),
            TypeKind::Struct { fields } => custom_struct(name, fields)
        };

        // The custom types the fields use, of the struct or of every variant of the enum, each
        // behind its field's cfg.
        let field_types = match &self.kind {
            TypeKind::Struct { fields } => fields
                .iter()
                .map(|f| (f.cfg_attrs.clone(), &f.ty))
                .collect::<Vec<_>>(),
            TypeKind::Enum { variants } => variants
                .iter()
                .flat_map(|v| v.fields.iter().map(|f| (utils::attr::cfg_attrs(&f.attrs), &f.ty)))
                .collect::<Vec<_>>(),
            TypeKind::UnitEnum { .. } => Vec::new()
        };
        let sub_types = field_types
            .iter()
            .map(|(cfg_attrs, ty)| {
                gated_chain(
                    cfg_attrs,
                    quote::quote!(<#ty as odra::schema::SchemaCustomTypes>::schema_types())
                )
            })
            .collect::<Vec<_>>();

        let enum_sub_types = match &self.kind {
            TypeKind::Enum { variants } => variants.iter().filter_map(|v| {
                match &v.fields {
                    Fields::Named(f) => {
                        let fields = f.named.iter().filter_map(|f| {
                            let name = f.ident.as_ref()?.to_string();
                            let ty = &f.ty;
                            let cfg_attrs = utils::attr::cfg_attrs(&f.attrs);
                            Some(quote::quote!(#(#cfg_attrs)* odra::schema::struct_member::<#ty>(#name)))
                        }).collect::<Vec<_>>();
                        let ty_name = format!("{}::{}", name, v.ident);
                        Some(quote::quote!(odra::schema::custom_struct(#ty_name, odra::prelude::vec![#(#fields),*])))
                    }
                    Fields::Unnamed(_) => None,
                    Fields::Unit => None
                }
            }).collect::<Vec<_>>(),
            _ => Vec::new()
        };

        let item = quote::quote! {
            #[automatically_derived]
            #[cfg(not(target_arch = "wasm32"))]
            impl odra::schema::SchemaCustomTypes for #ident {
                fn schema_types() -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>> {
                    odra::prelude::BTreeSet::<Option<odra::schema::casper_contract_schema::CustomType>>::new()
                        .into_iter()
                        .chain(odra::prelude::vec![Some(#custom_item)])
                        .chain(odra::prelude::vec![#(Some(#enum_sub_types)),*])
                        #(#sub_types)*
                        .collect::<odra::prelude::Vec<_>>()
                }
            }

            #[automatically_derived]
            #[cfg(not(target_arch = "wasm32"))]
            impl odra::schema::NamedCLTyped for #ident {
                fn ty() -> odra::schema::casper_contract_schema::NamedCLType {
                    odra::schema::casper_contract_schema::NamedCLType::Custom(odra::prelude::String::from(#name))
                }
            }

            #[automatically_derived]
            #[cfg(not(target_arch = "wasm32"))]
            impl odra::schema::SchemaCustomElement for #ident {}
        };

        item.to_tokens(tokens);
    }
}

fn custom_enum(name: &str, variants: &[VariantIR]) -> proc_macro2::TokenStream {
    let variants = variants.iter().map(|v| {
        let name = v.ident.to_string();
        let code = v.code;
        quote::quote!(odra::schema::enum_variant(#name, #code),)
    });

    quote::quote!(odra::schema::custom_enum(#name, odra::prelude::vec![#(#variants)*]))
}

/// An enum with data is serialized with the variant's position as its tag (`OdraTypeItem`), so
/// the position is the discriminant in the schema, whatever discriminant Rust gives the variant.
fn custom_complex_enum(enum_name: &str, variants: &[VariantIR]) -> proc_macro2::TokenStream {
    let variants = variants.iter().enumerate().map(|(index, v)| {
        let name = v.ident.to_string();
        let code = index as u16;
        match &v.fields {
            Fields::Named(_) => match v.fields.len() {
                0 => quote::quote!(odra::schema::enum_variant(#name, #code),),
                _ => {
                    let ty_name = format!("{}::{}", enum_name, name);
                    quote::quote!(odra::schema::enum_custom_type_variant(#name, #code, #ty_name),)
                }
            },
            // A tuple variant is typed as its one field, or as the tuple of its fields.
            Fields::Unnamed(unnamed) => {
                let tys = unnamed.unnamed.iter().map(|f| &f.ty).collect::<Vec<_>>();
                match tys.as_slice() {
                    [] => quote::quote!(odra::schema::enum_variant(#name, #code),),
                    [ty] => quote::quote!(odra::schema::enum_typed_variant::<#ty>(#name, #code),),
                    tys => quote::quote!(odra::schema::enum_typed_variant::<(#(#tys,)*)>(#name, #code),)
                }
            }
            Fields::Unit => quote::quote!(odra::schema::enum_variant(#name, #code),)
        }
    });
    quote::quote!(odra::schema::custom_enum(#enum_name, odra::prelude::vec![#(#variants)*]))
}
/// The struct's members, each behind its field's cfg.
fn custom_struct(name: &str, fields: &[TypeField]) -> proc_macro2::TokenStream {
    let members = fields.iter().map(|f| {
        let name = f.ident.to_string();
        let ty = &f.ty;
        let cfg_attrs = &f.cfg_attrs;
        quote::quote!(#(#cfg_attrs)* odra::schema::struct_member::<#ty>(#name))
    });

    quote::quote!(odra::schema::custom_struct(#name, odra::prelude::vec![#(#members,)*]))
}

impl TryFrom<&TypeIR> for SchemaCustomTypeItem {
    type Error = syn::Error;

    fn try_from(ir: &TypeIR) -> Result<Self, Self::Error> {
        Ok(Self {
            ty_ident: ir.ident(),
            kind: ir.kind().clone()
        })
    }
}

#[cfg(test)]
mod tests;
