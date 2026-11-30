use convert_case::{Case, Casing};
use odra_schema::casper_contract_schema::{CustomType, EnumVariant, StructMember, UserError};
use proc_macro2::TokenStream;
use quote::format_ident;
use syn::{parse_quote, punctuated::Punctuated, Token};

use crate::{
    error::{Error, Result},
    types::{OdraType, WasmType}
};

/// `#[wasm_bindgen] pub enum <Contract>Errors { .. }` for the user errors of a contract.
///
/// Nothing is emitted for a contract without errors: wasm-bindgen refuses to export an empty enum
/// ("cannot export empty enums to JS"), and no generated code refers to the type.
pub fn user_errors(contract_ident: &str, errors: &[UserError]) -> TokenStream {
    if errors.is_empty() {
        return TokenStream::new();
    }
    let errors = errors
        .iter()
        .map(|err| {
            let name = format_ident!("{}", err.name);
            let code = err.discriminant as isize;
            let description = err.description.clone().unwrap_or_default();
            quote::quote! {
                #[doc = #description]
                #name = #code
            }
        })
        .collect::<Vec<_>>();

    let name = format_ident!("{}Errors", contract_ident);
    quote::quote! {
        #[wasm_bindgen]
        #[derive(Debug, Clone)]
        pub enum #name {
            #(#errors),*
        }
    }
}

pub fn types_def<T: IntoIterator<Item = CustomType>>(types: T) -> Result<Vec<TokenStream>> {
    types
        .into_iter()
        .map(|custom_type| match custom_type {
            CustomType::Struct {
                name,
                members,
                description
            } => Ok(struct_def(
                &name.0,
                &members,
                description.unwrap_or_default()
            )),
            CustomType::Enum {
                name,
                variants,
                description
            } => enum_def(&name.0, &variants, description.unwrap_or_default())
        })
        .collect()
}

fn struct_def(name: &str, members: &[StructMember], description: String) -> TokenStream {
    let type_name = format_ident!("{}", name);
    let struct_fields = members.iter().map(field_def).collect::<Vec<syn::Field>>();

    let setters_getters = members
        .iter()
        .filter_map(|field| {
            let odra_ty = OdraType::from(&field.ty);
            if odra_ty.is_copyable() {
                return None;
            }

            let setter_code = setter_code(field);
            let getter_code = getter_code(field);
            Some(quote::quote! {
                #setter_code
                #getter_code
            })
        })
        .collect::<Vec<TokenStream>>();

    let field_args = members.iter().map(field_arg).collect::<Vec<syn::Field>>();

    let fields_init = members.iter().map(field_init).collect::<Vec<TokenStream>>();

    let field_names = members
        .iter()
        .map(|field| format_ident!("{}", field.name))
        .collect::<Vec<syn::Ident>>();

    let fields_deser = field_names
        .iter()
        .map(|ident| {
            parse_quote!(let (#ident, bytes) = odra_wasm_client::casper_types::bytesrepr::FromBytes::from_bytes(bytes)?;)
        })
        .collect::<Vec<syn::Stmt>>();

    let fields_ser = field_names
        .iter()
        .map(|ident| {
            parse_quote!(result.extend(odra_wasm_client::casper_types::bytesrepr::ToBytes::to_bytes(&self.#ident)?);)
        })
        .collect::<Vec<syn::Stmt>>();

    let fields_len = field_names
        .iter()
        .map(|ident| parse_quote!(result += self.#ident.serialized_length();))
        .collect::<Vec<syn::Stmt>>();

    quote::quote! {
        #[doc = #description]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[wasm_bindgen(getter_with_clone)]
        pub struct #type_name {
            #(#struct_fields),*
        }

        #[wasm_bindgen]
        impl #type_name {
            #[wasm_bindgen(constructor)]
            pub fn new(#(#field_args),*) -> Result<Self, JsError> {
                Ok(Self {
                    #(#fields_init),*
                })
            }

            #[wasm_bindgen(js_name = "toJson")]
            pub fn to_json(&self) -> JsValue {
                JsValue::from_serde(self).unwrap_or(JsValue::null())
            }

            #(#setters_getters)*
        }

        impl odra_wasm_client::casper_types::bytesrepr::FromBytes for #type_name {
            fn from_bytes(bytes: &[u8]) -> Result<(Self, &[u8]), odra_wasm_client::casper_types::bytesrepr::Error> {
                #(#fields_deser)*
                Ok((Self { #(#field_names),* }, bytes))
            }
        }

        impl odra_wasm_client::casper_types::bytesrepr::ToBytes for #type_name {
            fn to_bytes(
                &self
            ) -> Result<Vec<u8>, odra_wasm_client::casper_types::bytesrepr::Error> {
                let mut result = Vec::with_capacity(self.serialized_length());
                #(#fields_ser)*
                Ok(result)
            }
            fn serialized_length(&self) -> usize {
                let mut result = 0;
                #(#fields_len)*
                result
            }
        }

        impl odra_wasm_client::casper_types::CLTyped for #type_name {
            fn cl_type() -> odra_wasm_client::casper_types::CLType {
                odra_wasm_client::casper_types::CLType::Any
            }
        }

        impl odra_wasm_client::types::IntoOdraValue<#type_name> for #type_name {
            fn into_odra_value(self) -> Result<#type_name, JsError> {
                Ok(self)
            }
        }

        impl odra_wasm_client::types::IntoWasmValue<#type_name> for #type_name {
            fn to_wasm_value(self) -> Self {
                self
            }
        }
    }
}

/// A unit enum goes over the wire as one byte (`CLType::U8`), as `#[odra::odra_type]` writes it
/// (#732). The schema stores a `u16` discriminant, so a variant over 255 is an error rather than a
/// tag truncated to its low byte.
fn enum_def(name: &str, variants: &[EnumVariant], description: String) -> Result<TokenStream> {
    let tags = variants
        .iter()
        .map(|v| {
            u8::try_from(v.discriminant).map_err(|_| Error::EnumDiscriminantOutOfRange {
                enum_name: name.to_string(),
                variant: v.name.clone(),
                discriminant: v.discriminant
            })
        })
        .collect::<Result<Vec<u8>>>()?;
    let type_name = format_ident!("{}", name);
    let variants_expr = variants
        .iter()
        .map(|v| {
            let ident = format_ident!("{}", v.name);
            let discriminant = v.discriminant as isize;
            parse_quote!(#ident = #discriminant)
        })
        .collect::<Vec<syn::Expr>>();

    let match_arms = variants
        .iter()
        .zip(tags)
        .map(|(v, discriminant)| {
            let ident = format_ident!("{}", v.name);
            quote::quote!(#discriminant => Ok((Self::#ident, bytes)))
        })
        .collect::<Punctuated<TokenStream, Token![,]>>();

    Ok(quote::quote! {
        #[doc = #description]
        #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
        #[wasm_bindgen]
        pub enum #type_name {
            #(#variants_expr),*
        }

        impl odra_wasm_client::casper_types::bytesrepr::FromBytes for #type_name {
            fn from_bytes(bytes: &[u8]) -> Result<(Self, &[u8]), odra_wasm_client::casper_types::bytesrepr::Error> {
                let (result, bytes): (u8, _) = odra_wasm_client::casper_types::bytesrepr::FromBytes::from_bytes(bytes)?;
                match result {
                    #match_arms,
                    _ => Err(odra_wasm_client::casper_types::bytesrepr::Error::Formatting)
                }
            }
        }

        impl odra_wasm_client::casper_types::bytesrepr::ToBytes for #type_name {
            fn to_bytes(
                &self
            ) -> Result<Vec<u8>, odra_wasm_client::casper_types::bytesrepr::Error> {
                Ok(vec![(self.clone() as u8)])
            }
            fn serialized_length(&self) -> usize {
                odra_wasm_client::casper_types::bytesrepr::U8_SERIALIZED_LENGTH
            }
        }

        impl odra_wasm_client::casper_types::CLTyped for #type_name {
            fn cl_type() -> odra_wasm_client::casper_types::CLType {
                odra_wasm_client::casper_types::CLType::U8
            }
        }

        impl odra_wasm_client::types::IntoOdraValue<#type_name> for #type_name {
            fn into_odra_value(self) -> Result<#type_name, JsError> {
                Ok(self)
            }
        }

        impl odra_wasm_client::types::IntoWasmValue<#type_name> for #type_name {
            fn to_wasm_value(self) -> Self {
                self
            }
        }
    })
}

fn field_def(member: &StructMember) -> syn::Field {
    let odra_ty = OdraType::from(&member.ty);
    let field_name = format_ident!("{}", member.name);
    let js_name = member.name.to_case(Case::Camel);
    if odra_ty.is_copyable() {
        parse_quote!(#[wasm_bindgen(js_name = #js_name)] pub #field_name: #odra_ty)
    } else {
        parse_quote!(#[wasm_bindgen(js_name = #js_name)] #field_name: #odra_ty)
    }
}

fn field_init(member: &StructMember) -> proc_macro2::TokenStream {
    let field_name = format_ident!("{}", member.name);
    let odra_ty = OdraType::from(&member.ty);
    let wasm_ty = WasmType::from(&member.ty);
    if wasm_ty == odra_ty {
        return parse_quote!(#field_name);
    }
    quote::quote! {
        #field_name: odra_wasm_client::types::IntoOdraValue::into_odra_value(#field_name)?
    }
}

fn field_arg(member: &StructMember) -> syn::Field {
    let ty = WasmType::from(&member.ty);
    let field_name = format_ident!("{}", member.name);
    let js_name = member.name.to_case(Case::Camel);
    parse_quote!(#[wasm_bindgen(js_name = #js_name)] #field_name: #ty)
}

fn getter_code(member: &StructMember) -> proc_macro2::TokenStream {
    let ty = WasmType::from(&member.ty);
    let ident = format_ident!("{}", member.name);

    quote::quote! {
        #[wasm_bindgen(getter)]
        pub fn #ident(&self) -> #ty {
            odra_wasm_client::types::IntoWasmValue::to_wasm_value(self.#ident.clone())
        }
    }
}

fn setter_code(member: &StructMember) -> proc_macro2::TokenStream {
    let ty = WasmType::from(&member.ty);
    let ident = format_ident!("set_{}", member.name);
    let field_name = format_ident!("{}", member.name);

    quote::quote! {
        #[wasm_bindgen(setter)]
        pub fn #ident(&mut self, value: #ty) {
            self.#field_name = odra_wasm_client::types::IntoOdraValue::into_odra_value(value).unwrap();
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::codegen::custom_types::field_def;
    use odra_schema::casper_contract_schema::{NamedCLType, Type, TypeName};

    fn variant(name: &str, discriminant: u16) -> EnumVariant {
        EnumVariant {
            name: name.to_string(),
            description: None,
            discriminant,
            ty: Type(NamedCLType::Unit)
        }
    }

    /// One byte on the wire: 0 and 255 are the bounds, each variant gets its own match arm.
    #[test]
    fn enum_def_reads_and_writes_one_byte_tags() {
        let tokens = enum_def(
            "Mode",
            &[variant("Zero", 0), variant("Max", 255)],
            String::new()
        )
        .unwrap()
        .to_string();
        let arms = [
            quote::quote!(0u8 => Ok((Self::Zero, bytes))),
            quote::quote!(255u8 => Ok((Self::Max, bytes)))
        ];
        for arm in arms {
            assert!(tokens.contains(&arm.to_string()), "{tokens}");
        }
    }

    /// A discriminant over 255 used to be truncated: 257 and 1 both matched `1u8` (#790).
    #[test]
    fn enum_def_rejects_a_discriminant_over_255() {
        let result = enum_def(
            "Mode",
            &[variant("One", 1), variant("Big", 257)],
            String::new()
        );
        let err = result.unwrap_err();
        assert!(
            matches!(
                &err,
                Error::EnumDiscriminantOutOfRange { enum_name, variant, discriminant: 257 }
                    if enum_name == "Mode" && variant == "Big"
            ),
            "{err:?}"
        );
        assert_eq!(
            err.to_string(),
            "Enum `Mode`: variant `Big` has discriminant 257, but a unit enum is encoded as one byte (0-255)"
        );
    }

    #[test]
    fn types_def_reports_an_enum_discriminant_over_255() {
        let types = vec![CustomType::Enum {
            name: TypeName("Mode".to_string()),
            description: None,
            variants: vec![variant("Big", 256)]
        }];
        assert!(matches!(
            types_def(types),
            Err(Error::EnumDiscriminantOutOfRange {
                discriminant: 256,
                ..
            })
        ));
    }

    #[test]
    fn user_errors_are_an_enum() {
        let errors = [UserError {
            name: "TooMuch".to_string(),
            description: Some("Amount too big".to_string()),
            discriminant: 3
        }];
        let tokens = user_errors("Token", &errors);
        let expected = quote::quote!(
            #[wasm_bindgen]
            #[derive(Debug, Clone)]
            pub enum TokenErrors {
                #[doc = "Amount too big"]
                TooMuch = 3isize
            }
        );
        pretty_assertions::assert_eq!(tokens.to_string(), expected.to_string());
    }

    #[test]
    fn no_user_errors_no_enum() {
        // wasm-bindgen rejects `pub enum FlipperErrors {}` (#665).
        assert!(user_errors("Flipper", &[]).is_empty());
    }

    #[test]
    fn test_field_def() {
        let field = StructMember {
            name: "test".to_string(),
            description: None,
            ty: Type(NamedCLType::U128)
        };
        let tokens = field_def(&field);
        let expected = parse_quote!(#[wasm_bindgen(js_name = "test")] test: odra_wasm_client::casper_types::U128);
        pretty_assertions::assert_eq!(tokens, expected);

        let field = StructMember {
            name: "test_field_rust_style".to_string(),
            description: None,
            ty: Type(NamedCLType::String)
        };
        let tokens = field_def(&field);
        let expected = parse_quote!(#[wasm_bindgen(js_name = "testFieldRustStyle")] pub test_field_rust_style: String);
        pretty_assertions::assert_eq!(tokens, expected);
    }

    #[test]
    fn test_getter_code() {
        let field = StructMember {
            name: "test".to_string(),
            description: None,
            ty: Type(NamedCLType::U128)
        };
        let tokens = getter_code(&field);
        let expected = quote::quote!(
            #[wasm_bindgen(getter)]
            pub fn test(&self) -> odra_wasm_client::types::U128 {
                odra_wasm_client::types::IntoWasmValue::to_wasm_value(self.test.clone())
            }
        );
        pretty_assertions::assert_eq!(tokens.to_string(), expected.to_string());
    }

    #[test]
    fn test_setter_code() {
        let field = StructMember {
            name: "test".to_string(),
            description: None,
            ty: Type(NamedCLType::U128)
        };
        let tokens = setter_code(&field);
        let expected = quote::quote!(
            #[wasm_bindgen(setter)]
            pub fn set_test(&mut self, value: odra_wasm_client::types::U128) {
                self.test = odra_wasm_client::types::IntoOdraValue::into_odra_value(value).unwrap();
            }
        );
        pretty_assertions::assert_eq!(tokens.to_string(), expected.to_string());
    }
}
