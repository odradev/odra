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

    #[test]
    fn amount_is_reserved_in_a_payable_entry_point_only() {
        let payable: syn::ImplItemFn = syn::parse_quote!(
            #[odra(payable)]
            pub fn buy(&mut self, amount: u64) {}
        );
        let Err(error) = FnIR::try_new_impl(payable, ImplContext::default()) else {
            panic!("a payable entry point with an `amount` argument must be rejected");
        };
        assert!(error
            .to_string()
            .starts_with("`amount` is a reserved argument name in a payable entry point"));

        let not_payable: syn::ImplItemFn = syn::parse_quote!(
            pub fn transfer(&mut self, amount: u64) {}
        );
        assert!(FnIR::try_new_impl(not_payable, ImplContext::default()).is_ok());

        let payable_other_name: syn::ImplItemFn = syn::parse_quote!(
            #[odra(payable)]
            pub fn buy(&mut self, quantity: u64) {}
        );
        assert!(FnIR::try_new_impl(payable_other_name, ImplContext::default()).is_ok());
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

/// The host ref gets `try_x` for every entry point `x`, and `x_no_ret` and `try_x_no_ret` for one
/// that takes `&mut self` and returns a value: an entry point named like one of them is rejected
/// on its name, instead of rustc reporting a function defined twice on the macro call.
mod host_ref_name_collisions {
    use crate::ir::ModuleImplIR;
    use quote::quote;

    fn parse(item: proc_macro2::TokenStream) -> syn::Result<ModuleImplIR> {
        ModuleImplIR::try_from((&quote!(), &item))
    }

    fn messages(item: proc_macro2::TokenStream) -> Vec<String> {
        match parse(item) {
            Ok(_) => vec![],
            Err(err) => err.into_iter().map(|e| e.to_string()).collect()
        }
    }

    #[test]
    fn an_entry_point_named_like_the_try_version_of_another_is_rejected() {
        let expected = vec![
            "`try_transfer` is the name of the `try_` version of `transfer` the host ref \
             generates; rename one of the functions",
        ];
        assert_eq!(
            messages(quote! {
                impl Token {
                    pub fn transfer(&mut self, amount: U256) {}
                    pub fn try_transfer(&mut self, amount: U256) {}
                }
            }),
            expected
        );
        // Whatever the order, the function whose name is taken is reported.
        assert_eq!(
            messages(quote! {
                impl Token {
                    pub fn try_transfer(&mut self, amount: U256) {}
                    pub fn transfer(&mut self, amount: U256) {}
                }
            }),
            expected
        );
    }

    #[test]
    fn an_entry_point_named_like_a_no_ret_version_is_rejected() {
        assert_eq!(
            messages(quote! {
                impl Token {
                    pub fn swap(&mut self, amount: U256) -> U256 { amount }
                    pub fn swap_no_ret(&self) {}
                    pub fn try_swap_no_ret(&self) {}
                }
            }),
            vec![
                "`swap_no_ret` is the name of the `_no_ret` version of `swap` the host ref \
                 generates (`swap` takes `&mut self` and returns a value); rename one of the \
                 functions",
                "`try_swap_no_ret` is the name of the `try_.._no_ret` version of `swap` the host \
                 ref generates (`swap` takes `&mut self` and returns a value); rename one of the \
                 functions",
                // A different pair: `try_swap_no_ret` is also the `try_` version of `swap_no_ret`.
                "`try_swap_no_ret` is the name of the `try_` version of `swap_no_ret` the host ref \
                 generates; rename one of the functions"
            ]
        );
    }

    #[test]
    fn a_no_ret_name_is_free_when_no_no_ret_version_is_generated() {
        // `swap` takes `&self`, or returns nothing: the host ref has no `swap_no_ret`.
        assert!(parse(quote! {
            impl Token {
                pub fn swap(&self, amount: U256) -> U256 { amount }
                pub fn swap_no_ret(&mut self) {}
                pub fn get(&mut self) {}
                pub fn get_no_ret(&mut self) {}
            }
        })
        .is_ok());
    }

    #[test]
    fn two_generated_names_that_meet_are_rejected_on_the_later_function() {
        // `try_swap` gets `try_swap_no_ret` as its `_no_ret` version, `swap_no_ret` gets it as
        // its `try_` version.
        assert_eq!(
            messages(quote! {
                impl Token {
                    pub fn try_swap(&mut self) -> U256 { U256::zero() }
                    pub fn swap_no_ret(&self) {}
                }
            }),
            vec![
                "the host ref generates `try_swap_no_ret` twice: as the `_no_ret` version of \
                 `try_swap` and as the `try_` version of `swap_no_ret`; rename one of the \
                 functions"
            ]
        );
    }

    #[test]
    fn one_error_per_pair_of_functions() {
        // `try_transfer` is the `try_` version of `transfer`, and both get
        // `try_transfer_no_ret`: reported once.
        assert_eq!(
            messages(quote! {
                impl Token {
                    pub fn transfer(&mut self) -> U256 { U256::zero() }
                    pub fn try_transfer(&mut self) -> U256 { U256::zero() }
                }
            })
            .len(),
            1
        );
    }

    #[test]
    fn delegated_functions_are_checked_too() {
        assert_eq!(
            messages(quote! {
                impl Token {
                    pub fn try_name(&self) -> String { String::new() }
                    delegate! {
                        to self.metadata {
                            fn name(&self) -> String;
                        }
                    }
                }
            }),
            vec![
                "`try_name` is the name of the `try_` version of `name` the host ref generates; \
                 rename one of the functions"
            ]
        );
    }

    #[test]
    fn trait_impls_and_external_contracts_are_checked_too() {
        let message = "`try_transfer` is the name of the `try_` version of `transfer` the host \
                       ref generates; rename one of the functions";
        assert_eq!(
            messages(quote! {
                impl Transfer for Token {
                    fn transfer(&mut self) {}
                    fn try_transfer(&mut self) {}
                }
            }),
            vec![message]
        );
        assert_eq!(
            messages(quote! {
                pub trait Token {
                    fn transfer(&mut self);
                    fn try_transfer(&mut self);
                }
            }),
            vec![message]
        );
    }

    #[test]
    fn private_functions_are_not_entry_points() {
        // A private function is not in the host ref, so its name collides with nothing.
        assert!(parse(quote! {
            impl Token {
                pub fn transfer(&mut self) {}
                fn try_transfer(&mut self) {}
            }
        })
        .is_ok());
    }
}
