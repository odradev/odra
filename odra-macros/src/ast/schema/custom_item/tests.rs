use super::*;
use crate::test_utils;
use quote::quote;

#[test]
fn test_struct() {
    let ir = test_utils::mock::custom_struct();
    let item = SchemaCustomTypeItem::try_from(&ir).unwrap();
    let expected = quote!(
        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomTypes for MyType {
            fn schema_types(
            ) -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>>
            {
                odra::prelude::BTreeSet::<
                    Option<odra::schema::casper_contract_schema::CustomType>
                >::new()
                .into_iter()
                .chain(odra::prelude::vec![Some(odra::schema::custom_struct(
                    "MyType",
                    odra::prelude::vec![
                        odra::schema::struct_member::<String>("a"),
                        odra::schema::struct_member::<u32>("b"),
                    ]
                ))])
                .chain(odra::prelude::vec![])
                .chain(<String as odra::schema::SchemaCustomTypes>::schema_types())
                .chain(<u32 as odra::schema::SchemaCustomTypes>::schema_types())
                .collect::<odra::prelude::Vec<_>>()
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::NamedCLTyped for MyType {
            fn ty() -> odra::schema::casper_contract_schema::NamedCLType {
                odra::schema::casper_contract_schema::NamedCLType::Custom(
                    odra::prelude::String::from("MyType")
                )
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomElement for MyType {}
    );

    test_utils::assert_eq(item, expected);
}

/// A member behind `#[cfg]` is listed, and its custom types chained, only with the cfg on.
#[test]
fn test_struct_cfg_field() {
    let ir = test_utils::mock::custom_struct_with_cfg_field();
    let item = SchemaCustomTypeItem::try_from(&ir).unwrap();
    let expected = quote!(
        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomTypes for MyType {
            fn schema_types(
            ) -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>>
            {
                odra::prelude::BTreeSet::<
                    Option<odra::schema::casper_contract_schema::CustomType>
                >::new()
                .into_iter()
                .chain(odra::prelude::vec![Some(odra::schema::custom_struct(
                    "MyType",
                    odra::prelude::vec![
                        odra::schema::struct_member::<String>("a"),
                        #[cfg(feature = "extra")]
                        odra::schema::struct_member::<u32>("b"),
                    ]
                ))])
                .chain(odra::prelude::vec![])
                .chain(<String as odra::schema::SchemaCustomTypes>::schema_types())
                .chain({
                    let mut items = odra::prelude::vec::Vec::new();
                    #[cfg(feature = "extra")]
                    items.extend(<u32 as odra::schema::SchemaCustomTypes>::schema_types());
                    items
                })
                .collect::<odra::prelude::Vec<_>>()
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::NamedCLTyped for MyType {
            fn ty() -> odra::schema::casper_contract_schema::NamedCLType {
                odra::schema::casper_contract_schema::NamedCLType::Custom(
                    odra::prelude::String::from("MyType")
                )
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomElement for MyType {}
    );

    test_utils::assert_eq(item, expected);
}

/// The same for a named field of an enum variant: its member of the variant's struct and its
/// custom types.
#[test]
fn test_complex_enum_cfg_field() {
    let ir = test_utils::mock::custom_complex_enum_with_cfg_field();
    let item = SchemaCustomTypeItem::try_from(&ir).unwrap();
    let expected = quote!(
        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomTypes for MyType {
            fn schema_types(
            ) -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>>
            {
                odra::prelude::BTreeSet::<
                    Option<odra::schema::casper_contract_schema::CustomType>
                >::new()
                .into_iter()
                .chain(odra::prelude::vec![Some(odra::schema::custom_enum(
                    "MyType",
                    odra::prelude::vec![
                        odra::schema::enum_custom_type_variant("A", 0u16, "MyType::A"),
                        odra::schema::enum_typed_variant::<u32>("B", 1u16),
                    ]
                ))])
                .chain(odra::prelude::vec![
                    Some(odra::schema::custom_struct(
                        "MyType::A",
                        odra::prelude::vec![
                            #[cfg(feature = "extra")]
                            odra::schema::struct_member::<Point>("a"),
                            odra::schema::struct_member::<u32>("b")
                        ]
                    ))
                ])
                .chain({
                    let mut items = odra::prelude::vec::Vec::new();
                    #[cfg(feature = "extra")]
                    items.extend(<Point as odra::schema::SchemaCustomTypes>::schema_types());
                    items
                })
                .chain(<u32 as odra::schema::SchemaCustomTypes>::schema_types())
                .chain(<u32 as odra::schema::SchemaCustomTypes>::schema_types())
                .collect::<odra::prelude::Vec<_>>()
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::NamedCLTyped for MyType {
            fn ty() -> odra::schema::casper_contract_schema::NamedCLType {
                odra::schema::casper_contract_schema::NamedCLType::Custom(
                    odra::prelude::String::from("MyType")
                )
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomElement for MyType {}
    );

    test_utils::assert_eq(item, expected);
}

#[test]
fn test_unit_enum() {
    let ir = test_utils::mock::custom_enum();
    let item = SchemaCustomTypeItem::try_from(&ir).unwrap();
    let expected = quote!(
        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomTypes for MyType {
            fn schema_types(
            ) -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>>
            {
                odra::prelude::BTreeSet::<
                    Option<odra::schema::casper_contract_schema::CustomType>
                >::new()
                .into_iter()
                .chain(odra::prelude::vec![Some(odra::schema::custom_enum(
                    "MyType",
                    odra::prelude::vec![
                        odra::schema::enum_variant("A", 10u16),
                        odra::schema::enum_variant("B", 11u16),
                    ]
                ))])
                .chain(odra::prelude::vec![])
                .collect::<odra::prelude::Vec<_>>()
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::NamedCLTyped for MyType {
            fn ty() -> odra::schema::casper_contract_schema::NamedCLType {
                odra::schema::casper_contract_schema::NamedCLType::Custom(
                    odra::prelude::String::from("MyType")
                )
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomElement for MyType {}
    );

    test_utils::assert_eq(item, expected);
}

#[test]
fn test_complex_enum() {
    let ir = test_utils::mock::custom_complex_enum();
    let item = SchemaCustomTypeItem::try_from(&ir).unwrap();
    let expected = quote!(
        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomTypes for MyType {
            fn schema_types(
            ) -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>>
            {
                odra::prelude::BTreeSet::<
                    Option<odra::schema::casper_contract_schema::CustomType>
                >::new()
                .into_iter()
                .chain(odra::prelude::vec![Some(odra::schema::custom_enum(
                    "MyType",
                    odra::prelude::vec![
                        odra::schema::enum_custom_type_variant("A", 0u16, "MyType::A"),
                        odra::schema::enum_typed_variant::<(u32, String,)>("B", 1u16),
                        odra::schema::enum_variant("C", 2u16),
                        odra::schema::enum_variant("D", 3u16),
                    ]
                ))])
                .chain(odra::prelude::vec![
                    Some(odra::schema::custom_struct(
                        "MyType::A",
                        odra::prelude::vec![
                            odra::schema::struct_member::<String>("a"),
                            odra::schema::struct_member::<u32>("b")
                        ]
                    )),
                    Some(odra::schema::custom_struct(
                        "MyType::D",
                        odra::prelude::vec![]
                    ))
                ])
                .chain(<String as odra::schema::SchemaCustomTypes>::schema_types())
                .chain(<u32 as odra::schema::SchemaCustomTypes>::schema_types())
                .chain(<u32 as odra::schema::SchemaCustomTypes>::schema_types())
                .chain(<String as odra::schema::SchemaCustomTypes>::schema_types())
                .collect::<odra::prelude::Vec<_>>()
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::NamedCLTyped for MyType {
            fn ty() -> odra::schema::casper_contract_schema::NamedCLType {
                odra::schema::casper_contract_schema::NamedCLType::Custom(
                    odra::prelude::String::from("MyType")
                )
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomElement for MyType {}
    );

    test_utils::assert_eq(item, expected);
}

/// The bytes of an enum with data start with the variant's position, not with its Rust
/// discriminant, so the schema gives the position (#733).
#[test]
fn test_complex_enum_discriminants_are_positions() {
    let ir = test_utils::mock::custom_complex_enum_with_discriminants();
    let item = SchemaCustomTypeItem::try_from(&ir).unwrap();
    let expected = quote!(
        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomTypes for MyType {
            fn schema_types(
            ) -> odra::prelude::vec::Vec<Option<odra::schema::casper_contract_schema::CustomType>>
            {
                odra::prelude::BTreeSet::<
                    Option<odra::schema::casper_contract_schema::CustomType>
                >::new()
                .into_iter()
                .chain(odra::prelude::vec![Some(odra::schema::custom_enum(
                    "MyType",
                    odra::prelude::vec![
                        odra::schema::enum_variant("A", 0u16),
                        odra::schema::enum_typed_variant::<Point>("B", 1u16),
                        odra::schema::enum_variant("C", 2u16),
                    ]
                ))])
                .chain(odra::prelude::vec![])
                .chain(<Point as odra::schema::SchemaCustomTypes>::schema_types())
                .collect::<odra::prelude::Vec<_>>()
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::NamedCLTyped for MyType {
            fn ty() -> odra::schema::casper_contract_schema::NamedCLType {
                odra::schema::casper_contract_schema::NamedCLType::Custom(
                    odra::prelude::String::from("MyType")
                )
            }
        }

        #[automatically_derived]
        #[cfg(not(target_arch = "wasm32"))]
        impl odra::schema::SchemaCustomElement for MyType {}
    );

    test_utils::assert_eq(item, expected);
}
