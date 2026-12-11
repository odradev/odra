use crate::types::{OdraType, WasmType};
use convert_case::{Case, Casing};
use odra_schema::casper_contract_schema::{
    Argument, ContractSchema, CustomType, Entrypoint, NamedCLType
};
use proc_macro2::TokenStream;
use quote::{format_ident, ToTokens};
use syn::parse_quote;

/// The argument through which the proxy caller passes the attached CSPR to a payable entry point.
const CARGO_PURSE_ARG: &str = "__cargo_purse";

pub fn client(contract_schema: &ContractSchema) -> TokenStream {
    let client_name = format_ident!("{}WasmClient", contract_schema.contract_name);
    let struct_definition = client_struct_def(&client_name);
    let enums = enum_names(contract_schema);
    let implementation = contract_schema
        .entry_points
        .iter()
        .map(|ep| entry_point_def(ep, &enums))
        .collect::<Vec<_>>();

    quote::quote! {
        #struct_definition

        #[wasm_bindgen]
        impl #client_name {
            #[wasm_bindgen(constructor)]
            pub fn new(
                #[wasm_bindgen(js_name = "wasmClient")] wasm_client: &odra_wasm_client::OdraWasmClient,
                address: &odra_wasm_client::types::Address
            ) -> Self {
                #client_name {
                    wasm_client: wasm_client.clone(),
                    address: address.clone()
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

/// The custom types of the schema that are enums. The client makes them `#[wasm_bindgen]` enums,
/// which JS passes as plain numbers, not as classes.
fn enum_names(contract_schema: &ContractSchema) -> Vec<String> {
    contract_schema
        .types
        .iter()
        .filter_map(|ty| match ty {
            CustomType::Enum { name, .. } => Some(name.0.clone()),
            CustomType::Struct { .. } => None
        })
        .collect()
}

fn entry_point_def(ep: &Entrypoint, enums: &[String]) -> syn::ImplItemFn {
    let returns_value = ep.return_ty.0 != NamedCLType::Unit;
    let is_mut = ep.is_mutable;
    // Odra's schema marks a payable entry point with `is_payable` and also lists the
    // `__cargo_purse` argument the proxy caller fills in; either is enough.
    let is_payable = ep.is_payable || ep.arguments.iter().any(|arg| arg.name == CARGO_PURSE_ARG);

    if is_mut && returns_value {
        panic!("Mutable entry points with return values are not supported");
    } else if returns_value {
        getter_impl(ep, enums)
    } else if is_payable {
        payable_impl(ep, enums)
    } else if is_mut {
        mutable_impl(ep, enums)
    } else {
        getter_impl(ep, enums)
    }
}

fn getter_impl(ep: &Entrypoint, enums: &[String]) -> syn::ImplItemFn {
    let entry_point_ident = format_ident!("{}", &ep.name);
    let entry_point_str = &ep.name;
    let js_name = ep.name.to_case(Case::Camel);
    let args = ep
        .arguments
        .iter()
        .map(|arg| entry_point_arg(arg, enums))
        .collect::<Vec<_>>();
    let rt_args = ep
        .arguments
        .iter()
        .map(|arg| runtime_arg(arg, enums))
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

/// The amount is a parameter of the generated function and goes only to the proxy caller
/// (`call_payable_entry_point`), which hands it to the contract in the `__cargo_purse` it creates.
/// The contract's own runtime args are the schema's arguments without `__cargo_purse`.
/// Like the other class arguments (see [`is_borrowed`]), the amount is borrowed, so the page keeps
/// its `U512`.
fn payable_impl(ep: &Entrypoint, enums: &[String]) -> syn::ImplItemFn {
    let arguments = ep
        .arguments
        .iter()
        .filter(|arg| arg.name != CARGO_PURSE_ARG)
        .collect::<Vec<_>>();
    let entry_point_ident = format_ident!("{}", &ep.name);
    let entry_point_str = &ep.name;
    let js_name = ep.name.to_case(Case::Camel);
    let args = arguments
        .iter()
        .map(|arg| entry_point_arg(arg, enums))
        .collect::<Vec<_>>();
    let rt_args = arguments
        .iter()
        .map(|arg| runtime_arg(arg, enums))
        .collect::<Vec<TokenStream>>();

    let desc = ep.description.as_deref().unwrap_or("");
    let docs = quote::quote!(#[doc = #desc]);

    parse_quote! {
        #docs
        #[wasm_bindgen(js_name = #js_name)]
        pub async fn #entry_point_ident(&self, #(#args,)* #[wasm_bindgen(js_name = "attachedValue")] attached_value: &odra_wasm_client::types::U512) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
            self.wasm_client
                .call_payable_entry_point(
                    *self.address,
                    #entry_point_str,
                    odra_wasm_client::casper_types::runtime_args! { #(#rt_args),* },
                    **attached_value
                )
                .await
        }
    }
}

fn mutable_impl(ep: &Entrypoint, enums: &[String]) -> syn::ImplItemFn {
    let entry_point_ident = format_ident!("{}", &ep.name);
    let entry_point_str = &ep.name;
    let js_name = ep.name.to_case(Case::Camel);
    let args = ep
        .arguments
        .iter()
        .map(|arg| entry_point_arg(arg, enums))
        .collect::<Vec<_>>();
    let rt_args = ep
        .arguments
        .iter()
        .map(|arg| runtime_arg(arg, enums))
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

fn runtime_arg(arg: &Argument, enums: &[String]) -> TokenStream {
    let name = &arg.name;
    let ident = format_ident!("{}", name);
    let odra_ty = OdraType::from(&arg.ty);
    let value = if is_borrowed(&WasmType::from(&arg.ty), enums) {
        quote::quote!(#ident.clone())
    } else {
        quote::quote!(#ident)
    };
    quote::quote! { #name => odra_wasm_client::types::IntoOdraValue::<#odra_ty>::into_odra_value(#value)? }
}

fn entry_point_arg(fn_arg: &Argument, enums: &[String]) -> syn::FnArg {
    let arg_ident = format_ident!("{}", fn_arg.name);
    let js_name = fn_arg.name.to_case(Case::Camel);
    let ty = WasmType::from(&fn_arg.ty);
    if is_borrowed(&ty, enums) {
        parse_quote!(#[wasm_bindgen(js_name = #js_name)] #arg_ident: &#ty)
    } else {
        parse_quote!(#[wasm_bindgen(js_name = #js_name)] #arg_ident: #ty)
    }
}

/// Whether an argument of this type is taken by reference.
///
/// These types are JS classes backed by Rust objects. Taken by value, wasm-bindgen moves the
/// object into the call and frees it on the JS side, so a page that passes the same `Address` or
/// `U256` to a second call (or reads `.value` after the first) fails with "null pointer passed to
/// rust". By reference, the caller keeps its object; the call clones it.
///
/// A custom enum is not a class: wasm-bindgen passes it as a number and cannot borrow it (`&E`
/// does not compile), so it is taken by value like the other plain values.
fn is_borrowed(ty: &WasmType, enums: &[String]) -> bool {
    match ty {
        WasmType::U128
        | WasmType::U256
        | WasmType::U512
        | WasmType::Address
        | WasmType::URef
        | WasmType::PublicKey => true,
        WasmType::Custom(name) => !enums.contains(name),
        _ => false
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use odra_schema::casper_contract_schema::{Access, Type};
    use pretty_assertions::assert_eq;

    fn arg(name: &str, ty: NamedCLType) -> Argument {
        Argument {
            name: name.to_string(),
            description: None,
            ty: Type(ty),
            optional: false
        }
    }

    fn payable_ep(arguments: Vec<Argument>) -> Entrypoint {
        Entrypoint {
            name: "deposit".to_string(),
            description: Some("Docs of deposit".to_string()),
            is_mutable: true,
            is_payable: true,
            arguments,
            return_ty: Type(NamedCLType::Unit),
            is_contract_context: true,
            access: Access::Public
        }
    }

    fn expected_deposit() -> TokenStream {
        quote::quote! {
            #[doc = "Docs of deposit"]
            #[wasm_bindgen(js_name = "deposit")]
            pub async fn deposit(&self, #[wasm_bindgen(js_name = "memo")] memo: String, #[wasm_bindgen(js_name = "attachedValue")] attached_value: &odra_wasm_client::types::U512) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
                self.wasm_client
                    .call_payable_entry_point(
                        *self.address,
                        "deposit",
                        odra_wasm_client::casper_types::runtime_args! {
                            "memo" => odra_wasm_client::types::IntoOdraValue::<String>::into_odra_value(memo)?
                        },
                        **attached_value
                    )
                    .await
            }
        }
    }

    fn assert_tokens<T: ToTokens>(actual: T, expected: TokenStream) {
        assert_eq!(actual.to_token_stream().to_string(), expected.to_string());
    }

    /// The schema Odra's macros produce: `is_payable` and a `__cargo_purse` argument. The amount
    /// goes only to the proxy, not into the contract's own args.
    #[test]
    fn payable_entry_point_attaches_the_amount_through_the_proxy_only() {
        let ep = payable_ep(vec![
            arg("memo", NamedCLType::String),
            arg(CARGO_PURSE_ARG, NamedCLType::URef),
        ]);
        assert_tokens(entry_point_def(&ep, &[]), expected_deposit());
    }

    /// `is_payable` alone (a schema without the `__cargo_purse` argument) is enough.
    #[test]
    fn payable_flag_alone_makes_a_payable_call() {
        let ep = payable_ep(vec![arg("memo", NamedCLType::String)]);
        assert_tokens(entry_point_def(&ep, &[]), expected_deposit());
    }

    /// A `__cargo_purse` argument without the flag (older schemas) still makes a payable call.
    #[test]
    fn cargo_purse_argument_alone_makes_a_payable_call() {
        let mut ep = payable_ep(vec![
            arg("memo", NamedCLType::String),
            arg(CARGO_PURSE_ARG, NamedCLType::URef),
        ]);
        ep.is_payable = false;
        assert_tokens(entry_point_def(&ep, &[]), expected_deposit());
    }

    /// Class arguments (`Address`, `U256`, ...) are borrowed and cloned into the runtime args, so
    /// the page keeps its objects; plain values (`String`, `u32`, ...) are taken by value.
    #[test]
    fn class_arguments_are_borrowed() {
        let ep = Entrypoint {
            name: "transfer".to_string(),
            description: None,
            is_mutable: true,
            is_payable: false,
            arguments: vec![
                arg("recipient", NamedCLType::Key),
                arg("amount", NamedCLType::U256),
                arg("memo", NamedCLType::String),
            ],
            return_ty: Type(NamedCLType::Unit),
            is_contract_context: true,
            access: Access::Public
        };
        assert_tokens(
            entry_point_def(&ep, &[]),
            quote::quote! {
                #[doc = ""]
                #[wasm_bindgen(js_name = "transfer")]
                pub async fn transfer(&self, #[wasm_bindgen(js_name = "recipient")] recipient: &odra_wasm_client::types::Address, #[wasm_bindgen(js_name = "amount")] amount: &odra_wasm_client::types::U256, #[wasm_bindgen(js_name = "memo")] memo: String) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
                    self.wasm_client
                        .call_entry_point(
                            *self.address,
                            "transfer",
                            odra_wasm_client::casper_types::runtime_args! {
                                "recipient" => odra_wasm_client::types::IntoOdraValue::<odra_wasm_client::OdraAddress>::into_odra_value(recipient.clone())?,
                                "amount" => odra_wasm_client::types::IntoOdraValue::<odra_wasm_client::casper_types::U256>::into_odra_value(amount.clone())?,
                                "memo" => odra_wasm_client::types::IntoOdraValue::<String>::into_odra_value(memo)?
                            }
                        )
                        .await
                }
            }
        );
    }

    /// A custom struct is a class and is borrowed; a custom enum is a number in JS, which
    /// wasm-bindgen cannot borrow, so it is taken by value.
    #[test]
    fn custom_struct_is_borrowed_custom_enum_is_not() {
        let enums = vec!["Status".to_string()];
        let meta = arg("meta", NamedCLType::Custom("Meta".to_string()));
        let status = arg("status", NamedCLType::Custom("Status".to_string()));
        assert_tokens(
            entry_point_arg(&meta, &enums),
            quote::quote!(#[wasm_bindgen(js_name = "meta")] meta: &Meta)
        );
        assert_tokens(
            runtime_arg(&meta, &enums),
            quote::quote!("meta" => odra_wasm_client::types::IntoOdraValue::<Meta>::into_odra_value(meta.clone())?)
        );
        assert_tokens(
            entry_point_arg(&status, &enums),
            quote::quote!(#[wasm_bindgen(js_name = "status")] status: Status)
        );
        assert_tokens(
            runtime_arg(&status, &enums),
            quote::quote!("status" => odra_wasm_client::types::IntoOdraValue::<Status>::into_odra_value(status)?)
        );
    }

    /// A schema generated by Odra for a payable entry point.
    #[test]
    fn payable_entry_point_from_a_generated_schema() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../examples/resources/casper_contract_schemas/public_wallet_schema.json"
        );
        let schema: ContractSchema =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let deposit = schema
            .entry_points
            .iter()
            .find(|ep| ep.name == "deposit")
            .unwrap();
        assert_tokens(
            entry_point_def(deposit, &enum_names(&schema)),
            quote::quote! {
                #[doc = "Deposits the tokens into the contract."]
                #[wasm_bindgen(js_name = "deposit")]
                pub async fn deposit(&self, #[wasm_bindgen(js_name = "attachedValue")] attached_value: &odra_wasm_client::types::U512) -> Result<odra_wasm_client::cspr_click::TransactionResult, JsError> {
                    self.wasm_client
                        .call_payable_entry_point(
                            *self.address,
                            "deposit",
                            odra_wasm_client::casper_types::runtime_args! {},
                            **attached_value
                        )
                        .await
                }
            }
        );
    }
}
