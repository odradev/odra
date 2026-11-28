use odra_schema::casper_contract_schema::{NamedCLType, Type};
use quote::{format_ident, ToTokens};

pub struct OdraType(NamedCLType);

impl OdraType {
    pub fn is_copyable(&self) -> bool {
        match self.0.clone() {
            NamedCLType::Option(e) if OdraType(*e.clone()).is_copyable() => true,
            NamedCLType::List(e) if OdraType(*e.clone()).is_copyable() => true,
            NamedCLType::Result { ok, err }
                if OdraType(*ok.clone()).is_copyable() && OdraType(*err.clone()).is_copyable() =>
            {
                true
            }
            NamedCLType::String
            | NamedCLType::ByteArray(_)
            | NamedCLType::Bool
            | NamedCLType::I32
            | NamedCLType::I64
            | NamedCLType::U8
            | NamedCLType::U32
            | NamedCLType::U64
            | NamedCLType::Custom(_) => true,
            _ => false
        }
    }
}

impl ToTokens for OdraType {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        let ty = match self.0.clone() {
            NamedCLType::Bool => quote::quote!(bool),
            NamedCLType::I32 => quote::quote!(i32),
            NamedCLType::I64 => quote::quote!(i64),
            NamedCLType::U8 => quote::quote!(u8),
            NamedCLType::U32 => quote::quote!(u32),
            NamedCLType::U64 => quote::quote!(u64),
            NamedCLType::U128 => quote::quote!(odra_wasm_client::casper_types::U128),
            NamedCLType::U256 => quote::quote!(odra_wasm_client::casper_types::U256),
            NamedCLType::U512 => quote::quote!(odra_wasm_client::casper_types::U512),
            NamedCLType::Unit => quote::quote!(()),
            NamedCLType::String => quote::quote!(String),
            NamedCLType::Key => quote::quote!(odra_wasm_client::OdraAddress),
            NamedCLType::URef => quote::quote!(odra_wasm_client::casper_types::URef),
            NamedCLType::PublicKey => quote::quote!(odra_wasm_client::casper_types::PublicKey),
            NamedCLType::Option(inner) => {
                let inner = OdraType(*inner);
                quote::quote!(Option<#inner>)
            }
            NamedCLType::List(inner) => {
                let inner = OdraType(*inner);
                quote::quote!(Vec<#inner>)
            }
            NamedCLType::ByteArray(_n) => {
                quote::quote!(Vec<u8>)
            }
            NamedCLType::Result { ok, err } => {
                let ok = OdraType(*ok);
                let err = OdraType(*err);
                quote::quote!(Result<#ok, #err>)
            }
            NamedCLType::Map { key, value } => {
                let key = OdraType(*key);
                let value = OdraType(*value);
                quote::quote!(std::collections::BTreeMap<#key, #value>)
            }
            NamedCLType::Tuple1(inner) => {
                let i1 = OdraType(*inner[0].clone());
                quote::quote!( (#i1,) )
            }
            NamedCLType::Tuple2(inner) => {
                let i1 = OdraType(*inner[0].clone());
                let i2 = OdraType(*inner[1].clone());
                quote::quote!( (#i1, #i2) )
            }
            NamedCLType::Tuple3(inner) => {
                let i1 = OdraType(*inner[0].clone());
                let i2 = OdraType(*inner[1].clone());
                let i3 = OdraType(*inner[2].clone());
                quote::quote!( (#i1, #i2, #i3) )
            }
            NamedCLType::Custom(name) => {
                let ident = format_ident!("{}", name);
                quote::quote!(#ident)
            }
        };
        tokens.extend(ty);
    }
}

impl From<&Type> for OdraType {
    fn from(ty: &Type) -> Self {
        OdraType(ty.0.clone())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use odra_schema::casper_contract_schema::NamedCLType as T;

    fn b(t: T) -> Box<T> {
        Box::new(t)
    }

    fn copyable(t: T) -> bool {
        OdraType(t).is_copyable()
    }

    fn tokens(t: T) -> String {
        OdraType(t).to_token_stream().to_string()
    }

    fn quoted(ts: proc_macro2::TokenStream) -> String {
        ts.to_string()
    }

    #[test]
    fn copyable_types() {
        for t in [
            T::String,
            T::ByteArray(32),
            T::Bool,
            T::I32,
            T::I64,
            T::U8,
            T::U32,
            T::U64,
            T::Custom("MyType".to_string()),
            T::Option(b(T::U8)),
            T::List(b(T::String)),
            T::Result {
                ok: b(T::U32),
                err: b(T::Custom("E".to_string()))
            }
        ] {
            assert!(copyable(t.clone()), "{t:?} should be copyable");
        }
    }

    #[test]
    fn non_copyable_types() {
        for t in [
            T::U128,
            T::U256,
            T::U512,
            T::Unit,
            T::Key,
            T::URef,
            T::PublicKey,
            T::Option(b(T::U512)),
            T::List(b(T::Key)),
            T::Result {
                ok: b(T::U32),
                err: b(T::U256)
            },
            T::Result {
                ok: b(T::U256),
                err: b(T::U32)
            },
            T::Map {
                key: b(T::String),
                value: b(T::U8)
            },
            T::Tuple1([b(T::U8)]),
            T::Tuple2([b(T::U8), b(T::U8)]),
            T::Tuple3([b(T::U8), b(T::U8), b(T::U8)])
        ] {
            assert!(!copyable(t.clone()), "{t:?} should not be copyable");
        }
    }

    #[test]
    fn scalar_tokens() {
        let cases = [
            (T::Bool, quote::quote!(bool)),
            (T::I32, quote::quote!(i32)),
            (T::I64, quote::quote!(i64)),
            (T::U8, quote::quote!(u8)),
            (T::U32, quote::quote!(u32)),
            (T::U64, quote::quote!(u64)),
            (T::U128, quote::quote!(odra_wasm_client::casper_types::U128)),
            (T::U256, quote::quote!(odra_wasm_client::casper_types::U256)),
            (T::U512, quote::quote!(odra_wasm_client::casper_types::U512)),
            (T::Unit, quote::quote!(())),
            (T::String, quote::quote!(String)),
            (T::Key, quote::quote!(odra_wasm_client::OdraAddress)),
            (T::URef, quote::quote!(odra_wasm_client::casper_types::URef)),
            (
                T::PublicKey,
                quote::quote!(odra_wasm_client::casper_types::PublicKey)
            ),
            (T::ByteArray(32), quote::quote!(Vec<u8>)),
            (T::Custom("MyType".to_string()), quote::quote!(MyType))
        ];
        for (t, expected) in cases {
            assert_eq!(tokens(t.clone()), quoted(expected), "{t:?}");
        }
    }

    #[test]
    fn compound_tokens() {
        let cases = [
            (T::Option(b(T::U8)), quote::quote!(Option<u8>)),
            (T::List(b(T::String)), quote::quote!(Vec<String>)),
            (
                T::Result {
                    ok: b(T::U8),
                    err: b(T::String)
                },
                quote::quote!(Result<u8, String>)
            ),
            (
                T::Map {
                    key: b(T::String),
                    value: b(T::U64)
                },
                quote::quote!(std::collections::BTreeMap<String, u64>)
            ),
            (T::Tuple1([b(T::U8)]), quote::quote!((u8,))),
            (
                T::Tuple2([b(T::U8), b(T::String)]),
                quote::quote!((u8, String))
            ),
            (
                T::Tuple3([b(T::U8), b(T::String), b(T::Bool)]),
                quote::quote!((u8, String, bool))
            )
        ];
        for (t, expected) in cases {
            assert_eq!(tokens(t.clone()), quoted(expected), "{t:?}");
        }
    }
}
