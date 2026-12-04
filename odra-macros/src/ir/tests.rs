mod validation {
    use crate::ir::{function::ImplContext, FnIR, ModuleImplIR};

    #[test]
    fn test_not_reserved_fn_arg() {
        let code: syn::ImplItemFn = syn::parse_quote!(
            pub fn abc(&self, arg_name: u64) {}
        );
        let result = FnIR::try_new_impl(code, ImplContext::default());
        assert!(result.is_ok());
    }

    // The rejected arguments, attributes and names (reserved arguments, module arguments on an
    // impl or a trait, `payable` on `init`...) are covered by the compile-fail tests of the `odra`
    // crate (`tests/macros/fail`), which check the message and its span.

    #[test]
    fn test_module_args_factory_or_none_on_impl_are_allowed() {
        let item = quote::quote!(
            impl Token {
                pub fn transfer(&mut self) {}
            }
        );
        let attr = quote::quote!(factory = on);
        assert!(ModuleImplIR::try_from((&attr, &item)).is_ok());
        let attr = quote::quote!();
        assert!(ModuleImplIR::try_from((&attr, &item)).is_ok());
    }

    #[test]
    fn test_module_without_args_on_trait_is_allowed() {
        let item = quote::quote!(
            pub trait Token {
                fn transfer(&mut self);
            }
        );
        let attr = quote::quote!();
        assert!(ModuleImplIR::try_from((&attr, &item)).is_ok());
    }

    #[test]
    fn test_payable_regular_fn_is_allowed() {
        let code: syn::ImplItemFn = syn::parse_quote!(
            #[odra(payable)]
            pub fn deposit(&mut self) {}
        );
        assert!(FnIR::try_new_impl(code, ImplContext::default()).is_ok());
    }

    #[test]
    fn test_non_odra_attribute_on_constructor_is_allowed() {
        let code: syn::ImplItemFn = syn::parse_quote!(
            /// Initializes the contract.
            #[allow(dead_code)]
            pub fn init(&mut self) {}
        );
        assert!(FnIR::try_new_impl(code, ImplContext::default()).is_ok());
    }
}

mod rejected_items {
    use crate::test_utils::mock;

    #[test]
    fn a_module_with_more_fields_than_the_storage_index_holds() {
        assert!(mock::invalid_module_definition().is_err());
    }

    #[test]
    fn a_union_is_not_an_odra_type() {
        assert!(mock::custom_union().is_err());
    }

    #[test]
    fn a_unit_enum_code_over_255_is_not_an_odra_type() {
        // `odra_error` does not run this check (an error code is a `u16`), and an enum with
        // fields does not serialize the code.
        let cases = [
            ("enum E { A = 255, B = 0 }", true),
            ("enum E { A = 300, B = 44 }", false),
            ("enum E { A = 255, B }", false),
            ("enum E { A(u32), B = 300 }", true)
        ];
        for (item, accepted) in cases {
            let item: proc_macro2::TokenStream = item.parse().unwrap();
            let ir = crate::ir::TypeIR::try_from(&item).unwrap();
            assert_eq!(ir.check_unit_enum_codes().is_ok(), accepted, "{item}");
        }
    }
}

mod offchain {
    use crate::ir::{FnIR, ModuleImplIR};
    use quote::quote;

    fn parse(module: proc_macro2::TokenStream) -> syn::Result<ModuleImplIR> {
        ModuleImplIR::try_from((&quote!(), &module))
    }

    #[test]
    fn offchain_functions_are_split_from_the_entry_points() {
        let module = parse(quote! {
            impl Token {
                pub fn balance_of(&self, owner: &Address) -> U256 { U256::zero() }
                #[odra(offchain)]
                pub fn balances(&self, owners: Vec<Address>) -> Vec<U256> { vec![] }
            }
        })
        .unwrap();
        let names = |fns: Vec<&FnIR>| fns.into_iter().map(FnIR::name_str).collect::<Vec<_>>();
        assert_eq!(
            names(module.functions().iter().collect()),
            vec!["balance_of", "balances"]
        );
        assert_eq!(names(module.onchain_functions()), vec!["balance_of"]);
        assert_eq!(names(module.offchain_functions()), vec!["balances"]);
    }
}

mod raw_identifiers {
    use crate::ast::{FactoryModuleImplItem, ModuleImplItem};
    use crate::ir::{function::ImplContext, FnArgIR, FnIR, ModuleImplIR};
    use quote::{quote, ToTokens};

    // A raw identifier (`r#type`) names the entry point and the argument without its `r#`: the
    // wasm export of `fn r#type` is `type`, and every caller must use that name.
    fn module() -> ModuleImplIR {
        ModuleImplIR::try_from((
            &quote!(),
            &quote! {
                impl Token {
                    pub fn r#type(&self, r#in: u32, r#match: Option<u32>) -> u32 { r#in }
                }
            }
        ))
        .unwrap()
    }

    #[test]
    fn a_raw_function_and_argument_are_named_without_the_prefix() {
        let module = module();
        let function = &module.functions()[0];
        assert_eq!(function.name_str(), "type");
        assert_eq!(
            function
                .args()
                .iter()
                .map(FnArgIR::name_str)
                .collect::<Vec<_>>(),
            vec!["in", "match"]
        );
    }

    #[test]
    fn the_generated_code_names_the_entry_point_and_its_arguments_without_the_prefix() {
        let module = module();
        let expanded = [
            ModuleImplItem::try_from(&module)
                .unwrap()
                .to_token_stream()
                .to_string(),
            FactoryModuleImplItem::try_from(&module)
                .unwrap()
                .to_token_stream()
                .to_string()
        ];
        for code in expanded {
            assert!(!code.contains("\"r#"), "a raw name in a string: {code}");
            assert!(code.contains("\"type\""));
            assert!(code.contains("\"in\""));
            assert!(code.contains("\"match\""));
        }
    }

    #[test]
    fn a_raw_name_is_the_same_name_for_the_function_kinds_and_the_checks() {
        let module = ModuleImplIR::try_from((
            &quote!(),
            &quote! {
                impl Token {
                    pub fn r#init(&mut self) {}
                }
            }
        ))
        .unwrap();
        assert!(module.functions()[0].is_constructor());
        assert!(module.constructor().is_some());

        let reserved_fn: syn::ImplItemFn = syn::parse_quote!(
            pub fn r#env(&self) {}
        );
        assert!(FnIR::try_new_impl(reserved_fn, ImplContext::default()).is_err());
        let reserved_arg: syn::ImplItemFn = syn::parse_quote!(
            pub fn transfer(&mut self, r#gas: u64) {}
        );
        assert!(FnIR::try_new_impl(reserved_arg, ImplContext::default()).is_err());
    }

    #[test]
    fn a_raw_function_keeps_its_raw_rust_name() {
        let module = module();
        let function: &FnIR = &module.functions()[0];
        assert_eq!(function.name().to_string(), "r#type");
        assert_eq!(function.try_name().to_string(), "try_type");
    }
}

mod receiver_mutability {
    use crate::ir::ModuleImplIR;
    use quote::quote;

    fn parse(module: proc_macro2::TokenStream) -> syn::Result<ModuleImplIR> {
        ModuleImplIR::try_from((&quote!(), &module))
    }

    /// `is_mut` follows the reference (`&mut`), not the binding (`mut self`).
    #[test]
    fn is_mut_follows_the_reference_not_the_binding() {
        let module = parse(quote! {
            impl Counter {
                pub fn get(&self) -> u32 { 0 }
                pub fn set(&mut self) {}
                pub fn typed_get(self: &Self) -> u32 { 0 }
                pub fn typed_set(self: &mut Self) {}
                pub fn mut_binding_get(mut self: &Self) -> u32 { 0 }
                pub fn mut_binding_set(mut self: &mut Self) {}
            }
        })
        .unwrap();
        let is_mut = module
            .functions()
            .iter()
            .map(|f| (f.name_str(), f.is_mut()))
            .collect::<Vec<_>>();
        assert_eq!(
            is_mut,
            vec![
                ("get".to_string(), false),
                ("set".to_string(), true),
                ("typed_get".to_string(), false),
                ("typed_set".to_string(), true),
                ("mut_binding_get".to_string(), false),
                ("mut_binding_set".to_string(), true)
            ]
        );
    }

    #[test]
    fn offchain_rejects_a_typed_mut_receiver() {
        let module = parse(quote! {
            impl Token {
                #[odra(offchain)]
                pub fn balances(self: &mut Self) -> u32 { 0 }
            }
        });
        assert!(module.is_err());
    }

    #[test]
    fn offchain_accepts_a_mut_binding_to_a_shared_reference() {
        let module = parse(quote! {
            impl Token {
                #[odra(offchain)]
                pub fn balances(mut self: &Self) -> u32 { 0 }
            }
        });
        assert!(module.is_ok());
    }
}
