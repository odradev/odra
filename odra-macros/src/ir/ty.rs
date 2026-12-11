use proc_macro2::{Ident, Span};
use syn::spanned::Spanned;

use super::errors;
use crate::utils;

/// The struct or enum `#[odra::odra_type]` or `#[odra::odra_error]` is applied to: a struct
/// with named fields, or an enum whose explicit discriminants are `u16` literals.
pub struct TypeIR {
    code: syn::Item,
    ident: Ident,
    kind: TypeKind
}

/// The IR from the macro's token stream, for the test mocks.
#[cfg(test)]
impl TryFrom<&proc_macro2::TokenStream> for TypeIR {
    type Error = syn::Error;

    fn try_from(stream: &proc_macro2::TokenStream) -> Result<Self, Self::Error> {
        Self::try_new(syn::parse2(stream.clone())?)
    }
}

impl TypeIR {
    pub fn try_new(code: syn::Item) -> syn::Result<Self> {
        let (ident, kind) = match &code {
            syn::Item::Enum(e) => {
                validate_shape(
                    &e.generics,
                    e.variants.iter().flat_map(|v| {
                        v.attrs
                            .iter()
                            .chain(v.fields.iter().flat_map(|f| f.attrs.iter()))
                    })
                )?;
                validate_no_cfg_on_tuple_fields(e)?;
                let variants = VariantIR::try_all(&e.variants)?;
                let is_unit = variants.iter().all(|v| v.fields.is_empty());
                let kind = match is_unit {
                    true => TypeKind::UnitEnum { variants },
                    false => TypeKind::Enum { variants }
                };
                (e.ident.clone(), kind)
            }
            syn::Item::Struct(syn::ItemStruct {
                ident,
                fields,
                generics,
                ..
            }) => {
                validate_shape(generics, fields.iter().flat_map(|f| f.attrs.iter()))?;
                let fields = fields
                    .iter()
                    .map(|f| {
                        f.ident
                            .clone()
                            .map(|ident| TypeField {
                                ident,
                                ty: f.ty.clone(),
                                cfg_attrs: utils::attr::cfg_attrs(&f.attrs)
                            })
                            .ok_or_else(|| errors::type_fields_unnamed(fields))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                (ident.clone(), TypeKind::Struct { fields })
            }
            _ => return Err(errors::type_on_other_item(&code))
        };
        Ok(Self { code, ident, kind })
    }

    pub fn self_code(&self) -> &syn::Item {
        &self.code
    }

    pub fn ident(&self) -> Ident {
        self.ident.clone()
    }

    pub fn kind(&self) -> &TypeKind {
        &self.kind
    }

    /// The variants of an `#[odra::odra_error]` enum: bare names, as an error is only its code,
    /// with codes up to [errors::MAX_USER_ERROR_CODE].
    pub fn error_variants(&self) -> syn::Result<&[VariantIR]> {
        let variants = match &self.kind {
            TypeKind::UnitEnum { variants } | TypeKind::Enum { variants } => variants,
            TypeKind::Struct { .. } => return Err(errors::error_on_struct(&self.code))
        };
        errors::check_all(variants.iter().map(|v| {
            if !v.fields.is_empty() {
                Err(errors::error_variant_with_data(&v.ident, v.span))
            } else if v.code > errors::MAX_USER_ERROR_CODE {
                Err(errors::error_code_too_high(&v.ident, v.code, v.span))
            } else {
                Ok(())
            }
        }))?;
        Ok(variants)
    }

    /// A unit enum is serialized as one byte, its code, so every variant's code fits a `u8`;
    /// otherwise two variants could share a byte (`A = 300` is written as `44`). Every variant
    /// over 255 is reported. Other types have nothing to check.
    pub fn check_unit_enum_codes(&self) -> syn::Result<()> {
        let TypeKind::UnitEnum { variants } = &self.kind else {
            return Ok(());
        };
        errors::check_all(variants.iter().map(|v| match u8::try_from(v.code) {
            Ok(_) => Ok(()),
            Err(_) => Err(errors::unit_enum_code_not_u8(&v.ident, v.code, v.span))
        }))
    }
}

/// No field of a tuple variant is behind `#[cfg]`: its fields are bound and read by position,
/// which the generated code cannot do without the field. A named field can (see [TypeField]).
fn validate_no_cfg_on_tuple_fields(e: &syn::ItemEnum) -> syn::Result<()> {
    errors::check_all(
        e.variants
            .iter()
            .filter(|v| matches!(v.fields, syn::Fields::Unnamed(_)))
            .flat_map(|v| v.fields.iter())
            .flat_map(|f| utils::attr::cfg_attrs(&f.attrs))
            .map(|attr| Err(errors::cfg_on_tuple_field(&attr)))
    )
}

/// The type is one concrete type, and `#[odra(..)]` is not an attribute of its fields or
/// variants.
fn validate_shape<'a>(
    generics: &syn::Generics,
    inner_attrs: impl Iterator<Item = &'a syn::Attribute>
) -> syn::Result<()> {
    let generics_error = (!generics.params.is_empty())
        .then(|| errors::generics_not_supported(generics, "an Odra type"));
    let where_clause = generics
        .where_clause
        .as_ref()
        .map(|w| errors::where_clause_not_supported(w, "an Odra type"));
    let misplaced = inner_attrs
        .filter(|attr| attr.path().is_ident("odra"))
        .map(|attr| errors::odra_attr_misplaced(attr, "a field or a variant"));
    errors::check_all(
        generics_error
            .into_iter()
            .chain(where_clause)
            .chain(misplaced)
            .map(Err)
    )
}

/// What the type is, with the parts the emitters read.
#[derive(Clone)]
pub enum TypeKind {
    /// An enum of bare variants: one byte on the wire, its discriminant.
    UnitEnum {
        variants: Vec<VariantIR>
    },
    /// An enum with at least one variant carrying fields.
    Enum {
        variants: Vec<VariantIR>
    },
    Struct {
        fields: Vec<TypeField>
    }
}

/// A named field of an Odra struct. A field behind `#[cfg]` is written, read and listed in the
/// schema behind the same cfg: with the cfg off the type is serialized as if it had no such
/// field, with the cfg on exactly as before.
#[derive(Clone)]
pub struct TypeField {
    pub ident: Ident,
    pub ty: syn::Type,
    /// The field's `#[cfg]`s.
    pub cfg_attrs: Vec<syn::Attribute>
}

/// A variant of the enum with the code Rust gives it: its discriminant when written, else the
/// previous variant's code plus one. The code is the error's code and the tag of a serialized
/// unit enum.
#[derive(Clone)]
pub struct VariantIR {
    pub ident: Ident,
    pub fields: syn::Fields,
    pub code: u16,
    pub docs: Vec<String>,
    span: Span
}

impl VariantIR {
    /// Every variant with its code; every discriminant that is not a `u16` literal is reported.
    fn try_all<'a>(variants: impl IntoIterator<Item = &'a syn::Variant>) -> syn::Result<Vec<Self>> {
        let variants = variants.into_iter().collect::<Vec<_>>();
        let discriminants = errors::collect_all(variants.iter().map(|v| discriminant(v)))?;
        let mut next = 0u16;
        Ok(variants
            .into_iter()
            .zip(discriminants)
            .map(|(v, discriminant)| {
                let code = discriminant.unwrap_or(next);
                next = code.wrapping_add(1);
                Self {
                    ident: v.ident.clone(),
                    fields: v.fields.clone(),
                    code,
                    docs: utils::syn::string_docs(&v.attrs),
                    span: v.span()
                }
            })
            .collect())
    }
}

/// The variant's discriminant when written, which has to be a `u16` literal.
fn discriminant(variant: &syn::Variant) -> syn::Result<Option<u16>> {
    let Some((_, discriminant)) = &variant.discriminant else {
        return Ok(None);
    };
    let value = match discriminant {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Int(int),
            ..
        }) => int.base10_parse::<u16>().ok(),
        _ => None
    };
    value
        .map(Some)
        .ok_or_else(|| errors::discriminant_not_u16(discriminant))
}
