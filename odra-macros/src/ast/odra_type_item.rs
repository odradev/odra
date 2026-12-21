use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote, ToTokens};

use crate::{
    ast::{events_item::HasEventsImplItem, schema::SchemaCustomTypeItem},
    ir::{TypeField, TypeIR, TypeKind, VariantIR},
    utils
};

/// Emits everything `#[odra::odra_type]` adds to a type: the derives and trait impls
/// ([OdraTypeItem]) and its schema.
pub struct OdraTypeAttrItem {
    item: OdraTypeItem,
    schema: SchemaCustomTypeItem
}

impl TryFrom<&TypeIR> for OdraTypeAttrItem {
    type Error = syn::Error;

    fn try_from(ir: &TypeIR) -> Result<Self, Self::Error> {
        Ok(Self {
            item: OdraTypeItem::try_from(ir)?,
            schema: SchemaCustomTypeItem::try_from(ir)?
        })
    }
}

impl ToTokens for OdraTypeAttrItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        self.item.to_tokens(tokens);
        self.schema.to_tokens(tokens);
    }
}

/// Emits the user's struct or enum with `#[derive(Clone, PartialEq, Eq, Debug)]`, then
/// `impl FromBytes`, `impl ToBytes`, `impl CLTyped` and an empty `impl HasEvents` for it.
///
/// A unit enum is one byte, its discriminant. Any other enum is one byte of variant index
/// followed by the variant's fields in order, and a struct is its fields in order.
pub struct OdraTypeItem {
    item: syn::Item,
    ident: Ident,
    kind: TypeKind,
    has_events_impl: HasEventsImplItem
}

impl TryFrom<&TypeIR> for OdraTypeItem {
    type Error = syn::Error;

    fn try_from(ir: &TypeIR) -> Result<Self, Self::Error> {
        ir.check_unit_enum_codes()?;
        Ok(Self {
            item: ir.self_code().clone(),
            ident: ir.ident(),
            kind: ir.kind().clone(),
            has_events_impl: ir.try_into()?
        })
    }
}

impl ToTokens for OdraTypeItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let item = &self.item;
        let from_bytes_impl = self.impl_from_bytes();
        let to_bytes_impl = self.impl_to_bytes();
        let cl_typed_impl = self.impl_cl_typed();
        let has_events_impl = &self.has_events_impl;

        tokens.extend(quote! {
            #[derive(Clone, PartialEq, Eq, Debug)]
            #item
            #from_bytes_impl
            #to_bytes_impl
            #cl_typed_impl
            #has_events_impl
        });
    }
}

impl OdraTypeItem {
    /// `impl FromBytes`: `fn from_bytes(bytes) -> Result<(Self, rest), Error>`.
    fn impl_from_bytes(&self) -> TokenStream {
        let ident = &self.ident;
        let bytes = utils::ident::bytes();
        let read = utils::ident::result();

        let body = match &self.kind {
            TypeKind::Struct { fields } => {
                let (cfgs, names) = struct_fields(fields);
                quote! {
                    #(#cfgs let (#names, #bytes) = odra::casper_types::bytesrepr::FromBytes::from_bytes(#bytes)?;)*
                    Ok((Self { #(#cfgs #names),* }, #bytes))
                }
            }
            TypeKind::UnitEnum { variants } => {
                let arms = variants.iter().map(|v| {
                    let value = variant_constructor(v);
                    quote!(x if x == #value as u8 => Ok((#value, #bytes)))
                });
                quote! {
                    let (#read, #bytes): (u8, _) = odra::casper_types::bytesrepr::FromBytes::from_bytes(#bytes)?;
                    match #read {
                        #(#arms,)*
                        _ => Err(odra::casper_types::bytesrepr::Error::Formatting),
                    }
                }
            }
            TypeKind::Enum { variants } => {
                let arms = variants.iter().enumerate().map(|(index, v)| {
                    let index = index as u8;
                    let (cfgs, names) = variant_fields(v);
                    let value = variant_constructor(v);
                    quote! {
                        #index => {
                            #(#cfgs let (#names, #bytes) = odra::casper_types::bytesrepr::FromBytes::from_bytes(#bytes)?;)*
                            Ok((#value, #bytes))
                        }
                    }
                });
                quote! {
                    let (#read, #bytes): (u8, _) = odra::casper_types::bytesrepr::FromBytes::from_bytes(#bytes)?;
                    match #read {
                        #(#arms,)*
                        _ => Err(odra::casper_types::bytesrepr::Error::Formatting),
                    }
                }
            }
        };

        quote! {
            impl odra::casper_types::bytesrepr::FromBytes for #ident {
                fn from_bytes(#bytes: &[u8]) -> Result<(Self, &[u8]), odra::casper_types::bytesrepr::Error> {
                    #body
                }
            }
        }
    }

    /// `impl ToBytes`: `fn to_bytes(&self)` and `fn serialized_length(&self)`.
    fn impl_to_bytes(&self) -> TokenStream {
        let ident = &self.ident;
        let result = utils::ident::result();
        let u8_len = quote!(odra::casper_types::bytesrepr::U8_SERIALIZED_LENGTH);

        let (to_bytes_body, serialized_length_body) = match &self.kind {
            TypeKind::Struct { fields } => {
                let (cfgs, names) = struct_fields(fields);
                let writes = gated_stmts(&cfgs, names.iter().map(|name| {
                    quote!(#result.extend(odra::casper_types::bytesrepr::ToBytes::to_bytes(&self.#name)?);)
                }));
                let lengths = gated_stmts(
                    &cfgs,
                    names.iter().map(|name| quote!(#result += self.#name.serialized_length();))
                );
                (
                    quote! {
                        let mut #result = odra::prelude::vec::Vec::with_capacity(self.serialized_length());
                        #(#writes)*
                        Ok(#result)
                    },
                    quote! {
                        let mut #result = 0;
                        #(#lengths)*
                        #result
                    }
                )
            }
            TypeKind::UnitEnum { .. } => (
                quote!(Ok(odra::prelude::vec![self.clone() as u8])),
                quote!(#u8_len)
            ),
            TypeKind::Enum { variants } => {
                let to_bytes_arms = variants.iter().enumerate().map(|(index, v)| {
                    let index = index as u8;
                    let pattern = variant_pattern(v);
                    let (cfgs, names) = variant_fields(v);
                    let writes = gated_stmts(
                        &cfgs,
                        names.iter().map(|name| quote!(#result.extend_from_slice(&#name.to_bytes()?);))
                    );
                    quote! {
                        #pattern => {
                            let mut #result = odra::prelude::vec![#index];
                            #(#writes)*
                            Ok(#result)
                        }
                    }
                });
                let length_arms = variants.iter().map(|v| {
                    let pattern = variant_pattern(v);
                    let (cfgs, names) = variant_fields(v);
                    // A sum cannot leave out a term behind a cfg, statements can.
                    match cfgs.iter().all(TokenStream::is_empty) {
                        true => quote!(#pattern => #u8_len #(+ #names.serialized_length())*),
                        false => {
                            let lengths = gated_stmts(
                                &cfgs,
                                names.iter().map(|name| quote!(#result += #name.serialized_length();))
                            );
                            quote!(#pattern => {
                                let mut #result = #u8_len;
                                #(#lengths)*
                                #result
                            })
                        }
                    }
                });
                (
                    quote!(match self { #(#to_bytes_arms),* }),
                    quote!(match self { #(#length_arms),* })
                )
            }
        };

        quote! {
            impl odra::casper_types::bytesrepr::ToBytes for #ident {
                fn to_bytes(&self) -> Result<odra::prelude::vec::Vec<u8>, odra::casper_types::bytesrepr::Error> {
                    #to_bytes_body
                }

                fn serialized_length(&self) -> usize {
                    #serialized_length_body
                }
            }
        }
    }

    /// `impl CLTyped`: `U8` for a unit enum, `Any` for everything else.
    fn impl_cl_typed(&self) -> TokenStream {
        let ident = &self.ident;
        let cl_type = match &self.kind {
            TypeKind::UnitEnum { .. } => quote!(odra::casper_types::CLType::U8),
            TypeKind::Enum { .. } | TypeKind::Struct { .. } => quote!(odra::casper_types::CLType::Any)
        };

        quote! {
            impl odra::casper_types::CLTyped for #ident {
                fn cl_type() -> odra::casper_types::CLType {
                    #cl_type
                }
            }
        }
    }
}

/// The struct's fields: each one's `#[cfg]`s, to put before every statement, pattern field and
/// struct field that uses it, and its name.
fn struct_fields(fields: &[TypeField]) -> (Vec<TokenStream>, Vec<Ident>) {
    fields
        .iter()
        .map(|f| {
            let cfg_attrs = &f.cfg_attrs;
            (quote!(#(#cfg_attrs)*), f.ident.clone())
        })
        .unzip()
}

/// Each statement behind its field's cfg, as a block: a `#[cfg]` on an expression statement is
/// unstable, on a block it is not. A statement of a field without cfg stays as it is.
fn gated_stmts(
    cfgs: &[TokenStream],
    stmts: impl Iterator<Item = TokenStream>
) -> Vec<TokenStream> {
    cfgs.iter()
        .zip(stmts)
        .map(|(cfg, stmt)| match cfg.is_empty() {
            true => stmt,
            false => quote!(#cfg { #stmt })
        })
        .collect()
}

/// The variant's fields: each one's `#[cfg]`s, as in [struct_fields], and the name it is bound
/// to: its own for a named field, `f0`, `f1`, .. for a tuple variant (whose fields have no cfg,
/// see `TypeIR`).
fn variant_fields(variant: &VariantIR) -> (Vec<TokenStream>, Vec<Ident>) {
    variant
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let cfg_attrs = utils::attr::cfg_attrs(&field.attrs);
            let name = match &field.ident {
                Some(ident) => ident.clone(),
                None => format_ident!("f{}", index)
            };
            (quote!(#(#cfg_attrs)*), name)
        })
        .unzip()
}

/// `Self::A { a, b }`, `Self::B(f0, f1)` or `Self::C`, matching the variant with its fields
/// bound to [variant_fields].
fn variant_pattern(variant: &VariantIR) -> TokenStream {
    let ident = &variant.ident;
    let (cfgs, names) = variant_fields(variant);
    match &variant.fields {
        syn::Fields::Unit => quote!(Self::#ident),
        syn::Fields::Named(_) => quote!(Self::#ident { #(#cfgs #names),* }),
        syn::Fields::Unnamed(_) => quote!(Self::#ident(#(#names),*))
    }
}

/// The variant built from the bound [variant_fields]; for a unit variant, the same tokens as its
/// pattern.
fn variant_constructor(variant: &VariantIR) -> TokenStream {
    let ident = &variant.ident;
    let (cfgs, names) = variant_fields(variant);
    match &variant.fields {
        syn::Fields::Unit => quote!(Self::#ident),
        syn::Fields::Named(_) => quote!(Self::#ident { #(#cfgs #names,)* }),
        syn::Fields::Unnamed(_) => quote!(Self::#ident(#(#names,)*))
    }
}

#[cfg(test)]
mod tests;
