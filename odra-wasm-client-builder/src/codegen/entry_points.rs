use crate::types::{OdraType, WasmType};
use convert_case::{Case, Casing};
use odra_schema::casper_contract_schema::{
    Argument, ContractSchema, Entrypoint, NamedCLType, Type
};
use proc_macro2::TokenStream;
use quote::{format_ident, ToTokens};
use syn::{parse_quote, FnArg, PatIdent, PatType};

pub fn client(contract_schema: &ContractSchema) -> TokenStream {
    let client_name = format_ident!("{}WasmClient", contract_schema.contract_name);
    let struct_definition = client_struct_def(&client_name);
    let implementation = contract_schema
        .entry_points
        .iter()
        .map(entry_point_def)
        .collect::<Vec<_>>();

    quote::quote! {
        #struct_definition

        #[wasm_bindgen]
        impl #client_name {
            #[wasm_bindgen(constructor)]
            pub fn new(
                #[wasm_bindgen(js_name = "wasmClient")] wasm_client: &odra_wasm_client::OdraWasmClient,
                address: odra_wasm_client::types::Address
            ) -> Self {
                #client_name {
                    wasm_client: wasm_client.clone(),
                    address
                }
            }

            #(#implementation)*
        }
    }
}

fn client_struct_def<T: ToTokens>(client_name: &T) -> TokenStream {
    quote::quote! {
        #[wasm_bindgen]
        pub struct #client_name {
            wasm_client: odra_wasm_client::OdraWasmClient,
            address: odra_wasm_client::types::Address
        }
    }
}

fn entry_point_def(ep: &Entrypoint) -> syn::ImplItemFn {
    let returns_value = ep.return_ty.0 != NamedCLType::Unit;
    let is_mut = ep.is_mutable;
    let is_payable = ep.arguments.iter().any(|arg| arg.name == "__cargo_purse");

    if is_mut && returns_value {
        panic!("Mutable entry points with return values are not supported");
    } else if returns_value {
        getter_impl(ep)
    } else if is_payable {
        payable_impl(ep)
    } else if is_mut {
        mutable_impl(ep)
    } else {
        getter_impl(ep)
    }
}

fn getter_impl(ep: &Entrypoint) -> syn::ImplItemFn {
    let entry_point_ident = format_ident!("{}", &ep.name);
    let entry_point_str = &ep.name;
    let js_name = ep.name.to_case(Case::Camel);
    let args = ep.arguments.iter().map(entry_point_arg).collect::<Vec<_>>();
    let rt_args = ep
        .arguments
        .iter()
        .map(runtime_arg)
        .collect::<Vec<TokenStream>>();
    let wasm_ty = WasmType::from(&ep.return_ty);
    let odra_ty = OdraType::from(&ep.return_ty);

    let desc = ep.description.as_deref().unwrap_or("");
    let docs = quote::quote!(#[doc = #desc]);

    parse_quote! {
        #docs
        #[wasm_bindgen(js_name = #js_name)]
        pub async fn #entry_point_ident(&self, #(#args),*) -> Result<#wasm_ty, JsError> {
            self
                .wasm_client
                .call_entry_point_with_proxy::<#wasm_ty, #odra_ty>(*self.address, #entry_point_str, odra_wasm_client::casper_types::runtime_args! {
                    #(#rt_args),*
                })
                .await
        }
    }
}

fn payable_impl(ep: &Entrypoint) -> syn::ImplItemFn {
    let mut arguments = ep
        .arguments
        .iter()
        .filter(|arg| arg.name != "__cargo_purse")
        .cloned()
        .collect::<Vec<_>>();
    arguments.push(Argument {
        name: String::from("attached_value"),
        description: Some(String::from("Amount of CSPR to attach to the call.")),
        ty: Type(NamedCLType::U512),
        optional: false
    });
    let entry_point_ident = format_ident!("{}", &ep.name);
    let entry_point_str = &ep.name;
    let js_name = ep.name.to_case(Case::Camel);
    let args = arguments.iter().map(entry_point_arg).collect::<Vec<_>>();
    let rt_args = arguments
        .iter()
        .map(runtime_arg)
        .collect::<Vec<TokenStream>>();

    let desc = ep.description.as_deref().unwrap_or("");
    let docs = quote::quote!(#[doc = #desc]);

    let args = args.into_iter().map(|arg| {
        if let FnArg::Typed(PatType { pat: box syn::Pat::Ident(PatIdent { ident, .. }), .. }) = &arg {
            if ident == "__cargo_purse" {
                parse_quote!(#[wasm_bindgen(js = "attachedValue")] attached_value: odra_wasm_client::types::U512)
            } else {
                arg
            }
        } else {
            arg
        }
    }).collect::<Vec<_>>();

    parse_quote! {
        #docs
        #[wasm_bindgen(js_name = #js_name)]
        pub async fn #entry_point_ident(&self, #(#args),*) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
            self.wasm_client
                .call_payable_entry_point(
                    *self.address,
                    #entry_point_str,
                    odra_wasm_client::casper_types::runtime_args! { #(#rt_args),* },
                    *attached_value
                )
                .await
        }
    }
}

fn mutable_impl(ep: &Entrypoint) -> syn::ImplItemFn {
    let entry_point_ident = format_ident!("{}", &ep.name);
    let entry_point_str = &ep.name;
    let js_name = ep.name.to_case(Case::Camel);
    let args = ep.arguments.iter().map(entry_point_arg).collect::<Vec<_>>();
    let rt_args = ep
        .arguments
        .iter()
        .map(runtime_arg)
        .collect::<Vec<TokenStream>>();
    let desc = ep.description.as_deref().unwrap_or("");
    let docs = quote::quote!(#[doc = #desc]);

    parse_quote! {
        #docs
        #[wasm_bindgen(js_name = #js_name)]
        pub async fn #entry_point_ident(&self, #(#args),*) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
            self.wasm_client
                .call_entry_point(
                    *self.address,
                    #entry_point_str,
                    odra_wasm_client::casper_types::runtime_args! {
                        #(#rt_args),*
                    }
                )
                .await
        }
    }
}

fn runtime_arg(arg: &Argument) -> TokenStream {
    let name = &arg.name;
    let ident = format_ident!("{}", name);
    let odra_ty = OdraType::from(&arg.ty);
    quote::quote! { #name => odra_wasm_client::types::IntoOdraValue::<#odra_ty>::into_odra_value(#ident)? }
}

fn entry_point_arg(fn_arg: &Argument) -> syn::FnArg {
    let arg_ident = format_ident!("{}", fn_arg.name);
    let js_name = fn_arg.name.to_case(Case::Camel);
    let ty = WasmType::from(&fn_arg.ty);
    parse_quote!(#[wasm_bindgen(js_name = #js_name)] #arg_ident: #ty)
}

#[cfg(test)]
mod test {
    use super::*;
    use odra_schema::casper_contract_schema::{Access, StorageKind, Toolkit};
    use pretty_assertions::assert_eq;

    fn arg(name: &str, ty: NamedCLType) -> Argument {
        Argument {
            name: name.to_string(),
            description: None,
            ty: Type(ty),
            optional: false
        }
    }

    fn ep(
        name: &str,
        is_mutable: bool,
        arguments: Vec<Argument>,
        return_ty: NamedCLType
    ) -> Entrypoint {
        Entrypoint {
            name: name.to_string(),
            description: Some(format!("Docs of {name}")),
            is_mutable,
            is_payable: false,
            arguments,
            return_ty: Type(return_ty),
            is_contract_context: true,
            access: Access::Public
        }
    }

    fn assert_tokens<T: ToTokens>(actual: T, expected: TokenStream) {
        assert_eq!(actual.to_token_stream().to_string(), expected.to_string());
    }

    #[test]
    fn getter_calls_the_proxy() {
        let ep = ep(
            "balance_of",
            false,
            vec![arg("owner_key", NamedCLType::Key)],
            NamedCLType::U256
        );
        assert_tokens(
            entry_point_def(&ep),
            quote::quote! {
                #[doc = "Docs of balance_of"]
                #[wasm_bindgen(js_name = "balanceOf")]
                pub async fn balance_of(&self, #[wasm_bindgen(js_name = "ownerKey")] owner_key: odra_wasm_client::types::Address) -> Result<odra_wasm_client::types::U256, JsError> {
                    self
                        .wasm_client
                        .call_entry_point_with_proxy::<odra_wasm_client::types::U256, odra_wasm_client::casper_types::U256>(*self.address, "balance_of", odra_wasm_client::casper_types::runtime_args! {
                            "owner_key" => odra_wasm_client::types::IntoOdraValue::<odra_wasm_client::OdraAddress>::into_odra_value(owner_key)?
                        })
                        .await
                }
            }
        );
    }

    /// A non-mutable entry point that returns nothing is still a getter.
    #[test]
    fn view_without_return_value_is_a_getter() {
        let ep = ep("ping", false, vec![], NamedCLType::Unit);
        assert_tokens(
            entry_point_def(&ep),
            quote::quote! {
                #[doc = "Docs of ping"]
                #[wasm_bindgen(js_name = "ping")]
                pub async fn ping(&self, ) -> Result<(), JsError> {
                    self
                        .wasm_client
                        .call_entry_point_with_proxy::<(), ()>(*self.address, "ping", odra_wasm_client::casper_types::runtime_args! {
                        })
                        .await
                }
            }
        );
    }

    #[test]
    fn mutable_entry_point_sends_a_transaction() {
        let mut ep = ep(
            "set_value",
            true,
            vec![
                arg("new_value", NamedCLType::U512),
                arg("flag", NamedCLType::Bool),
            ],
            NamedCLType::Unit
        );
        ep.description = None;
        assert_tokens(
            entry_point_def(&ep),
            quote::quote! {
                #[doc = ""]
                #[wasm_bindgen(js_name = "setValue")]
                pub async fn set_value(&self, #[wasm_bindgen(js_name = "newValue")] new_value: odra_wasm_client::types::U512, #[wasm_bindgen(js_name = "flag")] flag: bool) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
                    self.wasm_client
                        .call_entry_point(
                            *self.address,
                            "set_value",
                            odra_wasm_client::casper_types::runtime_args! {
                                "new_value" => odra_wasm_client::types::IntoOdraValue::<odra_wasm_client::casper_types::U512>::into_odra_value(new_value)?,
                                "flag" => odra_wasm_client::types::IntoOdraValue::<bool>::into_odra_value(flag)?
                            }
                        )
                        .await
                }
            }
        );
    }

    /// Records current behaviour that looks wrong: the schema marks a payable entry point with
    /// `is_payable`, but the builder only looks for a `__cargo_purse` argument, which odra-schema
    /// never emits. A payable entry point becomes a plain call that attaches no value.
    #[test]
    fn payable_flag_alone_makes_a_plain_call() {
        let mut ep = ep("deposit", true, vec![], NamedCLType::Unit);
        ep.is_payable = true;
        let code = entry_point_def(&ep).to_token_stream().to_string();
        assert!(code.contains("call_entry_point ("), "{code}");
        assert!(!code.contains("attached_value"), "{code}");
    }

    #[test]
    fn cargo_purse_argument_makes_a_payable_call() {
        let ep = ep(
            "deposit",
            true,
            vec![
                arg("__cargo_purse", NamedCLType::URef),
                arg("memo", NamedCLType::String),
            ],
            NamedCLType::Unit
        );
        assert_tokens(
            entry_point_def(&ep),
            quote::quote! {
                #[doc = "Docs of deposit"]
                #[wasm_bindgen(js_name = "deposit")]
                pub async fn deposit(&self, #[wasm_bindgen(js_name = "memo")] memo: String, #[wasm_bindgen(js_name = "attachedValue")] attached_value: odra_wasm_client::types::U512) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
                    self.wasm_client
                        .call_payable_entry_point(
                            *self.address,
                            "deposit",
                            odra_wasm_client::casper_types::runtime_args! {
                                "memo" => odra_wasm_client::types::IntoOdraValue::<String>::into_odra_value(memo)?,
                                "attached_value" => odra_wasm_client::types::IntoOdraValue::<odra_wasm_client::casper_types::U512>::into_odra_value(attached_value)?
                            },
                            *attached_value
                        )
                        .await
                }
            }
        );
    }

    /// A view with a `__cargo_purse` argument still goes through the proxy.
    #[test]
    fn view_with_cargo_purse_is_a_getter() {
        let ep = ep(
            "quote",
            false,
            vec![arg("__cargo_purse", NamedCLType::URef)],
            NamedCLType::U8
        );
        let code = entry_point_def(&ep).to_token_stream().to_string();
        assert!(code.contains("call_entry_point_with_proxy"), "{code}");
    }

    #[test]
    #[should_panic(expected = "Mutable entry points with return values are not supported")]
    fn mutable_entry_point_with_return_value_panics() {
        entry_point_def(&ep("take", true, vec![], NamedCLType::U8));
    }

    #[test]
    fn client_wraps_the_entry_points() {
        let schema = ContractSchema {
            casper_contract_schema_version: 1,
            toolchain: String::new(),
            toolkit: Toolkit {
                name: String::new(),
                version: String::new()
            },
            authors: vec![],
            repository: None,
            homepage: None,
            contract_name: "Flipper".to_string(),
            contract_version: String::new(),
            types: vec![],
            errors: vec![],
            entry_points: vec![
                ep("flip", true, vec![], NamedCLType::Unit),
                ep("get", false, vec![], NamedCLType::Bool),
            ],
            events: vec![],
            call: None,
            storage: StorageKind::Module { fields: vec![] }
        };
        let flip = entry_point_def(&schema.entry_points[0]);
        let get = entry_point_def(&schema.entry_points[1]);
        assert_tokens(
            client(&schema),
            quote::quote! {
                #[wasm_bindgen]
                pub struct FlipperWasmClient {
                    wasm_client: odra_wasm_client::OdraWasmClient,
                    address: odra_wasm_client::types::Address
                }

                #[wasm_bindgen]
                impl FlipperWasmClient {
                    #[wasm_bindgen(constructor)]
                    pub fn new(
                        #[wasm_bindgen(js_name = "wasmClient")] wasm_client: &odra_wasm_client::OdraWasmClient,
                        address: odra_wasm_client::types::Address
                    ) -> Self {
                        FlipperWasmClient {
                            wasm_client: wasm_client.clone(),
                            address
                        }
                    }

                    #flip
                    #get
                }
            }
        );
    }
}
