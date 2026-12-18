use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote, ToTokens};
use syn::parse_quote;

use crate::{
    ast::{
        factory::FactoryWasmFnsItem,
        parts_utils::{CfgGated, UsePreludeItem, UseSuperItem},
        Target
    },
    ir::{FnArgIR, FnIR, FnType, ModuleImplIR},
    utils
};

/// Emits `mod __xxx_wasm_parts`, compiled only for wasm32 and only when the crate is built for
/// this module: the `entry_points()` listing, the `call()` installer, for a factory its
/// `new_contract` / `upgrade_child_contract` / `batch_upgrade_child_contract`, and one
/// `#[no_mangle]` function per entry point that runs it through the exec parts.
pub struct ModuleWasmPartsItem {
    module_name: String,
    mod_ident: Ident,
    entry_points_fn: EntryPointsFnItem,
    call_fn: CallFnItem,
    factory_fns: Option<FactoryWasmFnsItem>,
    entry_points: Vec<CfgGated<NoMangleFnItem>>,
    /// `factory_of = Child`: the `init` / `upgrade` exports the factory does not have itself,
    /// for the child.
    child_only_fns: Vec<NoMangleFnItem>
}

impl ModuleWasmPartsItem {
    pub(crate) fn try_new(module: &ModuleImplIR, kind: Target) -> syn::Result<Self> {
        let functions = match kind {
            Target::Module => module.onchain_functions(),
            Target::Factory => module.functions().iter().collect()
        };
        let exec_parts_mod_ident = module.exec_parts_mod_ident();
        let child_of = match kind {
            Target::Module => module.factory_of(),
            Target::Factory => None
        };
        let child_only_fns = child_of
            .iter()
            .flat_map(|child| {
                [
                    (module.constructor().is_none(), "init", "__odra_child_init"),
                    (module.upgrader().is_none(), "upgrade", "__odra_child_upgrade")
                ]
                .into_iter()
                .filter(|(missing, _, _)| *missing)
                .map(|(_, name, child_fn)| NoMangleFnItem::child_only(name, child, child_fn))
            })
            .collect();
        Ok(Self {
            module_name: module.module_str(),
            mod_ident: module.wasm_parts_mod_ident(),
            entry_points_fn: EntryPointsFnItem::new(module, kind, &functions, child_of.clone()),
            call_fn: CallFnItem::try_new(module, kind)?,
            factory_fns: match kind {
                Target::Module => None,
                Target::Factory => Some(FactoryWasmFnsItem::try_from(module)?)
            },
            entry_points: functions
                .iter()
                .map(|f| {
                    let item = NoMangleFnItem::new(f, &exec_parts_mod_ident, kind);
                    let item = match &child_of {
                        Some(child) if f.is_constructor() => {
                            item.with_child_dispatch(child, "__odra_child_init")
                        }
                        Some(child) if f.is_upgrader() => {
                            item.with_child_dispatch(child, "__odra_child_upgrade")
                        }
                        _ => item
                    };
                    CfgGated::new(f, item)
                })
                .collect(),
            child_only_fns
        })
    }
}

impl TryFrom<&ModuleImplIR> for ModuleWasmPartsItem {
    type Error = syn::Error;

    fn try_from(module: &ModuleImplIR) -> Result<Self, Self::Error> {
        Self::try_new(module, Target::Module)
    }
}

impl ToTokens for ModuleWasmPartsItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self {
            module_name,
            mod_ident,
            entry_points_fn,
            call_fn,
            factory_fns,
            entry_points,
            child_only_fns
        } = self;
        let odra_module_attr = utils::attr::odra_module(module_name);
        let use_super = UseSuperItem;
        let use_prelude = UsePreludeItem;

        tokens.extend(quote! {
            #[cfg(target_arch = "wasm32")]
            #odra_module_attr
            mod #mod_ident {
                #use_super
                #use_prelude

                #entry_points_fn
                #call_fn
                #factory_fns
                #(#entry_points)*
                #(#child_only_fns)*
            }
        });
    }
}

/// Emits `fn entry_points() -> EntryPoints` listing the contract's entry points. A module lists
/// its entry points as installed; a factory lists them as templates (what a call to a child looks
/// like) plus its own three, and also emits `fn child_contract_entry_points()` with the installed
/// form, which `new_contract` and the upgrades hand to the host.
struct EntryPointsFnItem {
    entry_points: Vec<CfgGated<syn::Expr>>,
    child_entry_points: Option<Vec<CfgGated<syn::Expr>>>,
    /// `factory_of = Child`: the child's entry points are added as templates.
    child_of: Option<syn::Path>
}

impl EntryPointsFnItem {
    fn new(
        module: &ModuleImplIR,
        kind: Target,
        functions: &[&FnIR],
        child_of: Option<syn::Path>
    ) -> Self {
        match kind {
            Target::Module => Self {
                entry_points: functions.iter().copied().map(gated_installed_entry_point).collect(),
                child_entry_points: None,
                child_of
            },
            Target::Factory => Self {
                entry_points: functions
                    .iter()
                    .copied()
                    .map(|f| CfgGated::new(f, template_entry_point(f)))
                    .chain(
                        [
                            factory_ep(parameters(&module.factory_fn())),
                            factory_upgrade_ep(parameters(&module.factory_upgrade_fn())),
                            factory_batch_upgrade_ep()
                        ]
                        .map(CfgGated::ungated)
                    )
                    .collect(),
                child_entry_points: Some(
                    functions
                        .iter()
                        .copied()
                        .map(gated_installed_entry_point)
                        .collect()
                ),
                child_of: None
            }
        }
    }
}

impl ToTokens for EntryPointsFnItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {

        let listing = |fn_ident: Ident, items: &[CfgGated<syn::Expr>], child_of: Option<&syn::Path>| {
            let adds = items
                .iter()
                .map(|item| item.map(|ep| quote!(entry_points.add(#ep);)));
            let result = match child_of {
                Some(child) => quote! {
                    odra::odra_casper_wasm_env::host_functions::with_child_templates(
                        entry_points,
                        <#child as odra::factory::FactoryChild>::child_code().entry_points()
                    )
                },
                None => quote!(entry_points)
            };
            quote! {
                #[inline]
                fn #fn_ident() -> odra::casper_types::EntryPoints {
                    use odra::entry_point::EntityEntryPointsExt;
                    let mut entry_points = odra::casper_types::EntryPoints::new();
                    #(#adds)*
                    #result
                }
            }
        };

        tokens.extend(listing(
            format_ident!("entry_points"),
            &self.entry_points,
            self.child_of.as_ref()
        ));
        if let Some(items) = &self.child_entry_points {
            tokens.extend(listing(format_ident!("child_contract_entry_points"), items, None));
        }
    }
}

/// Emits `#[no_mangle] fn call()`, the installer the host runs on deploy and on upgrade. A module
/// reads its `init` (or `upgrade`) arguments from the call and forwards them; a factory has none.
struct CallFnItem {
    kind: Target,
    module_ident: Ident,
    init_args: Option<Vec<FnArgIR>>,
    upgrade_args: Option<Vec<FnArgIR>>
}

impl CallFnItem {
    fn try_new(module: &ModuleImplIR, kind: Target) -> syn::Result<Self> {
        Ok(Self {
            kind,
            module_ident: module.module_ident(),
            init_args: module.constructor().map(|f| f.args().to_vec()),
            upgrade_args: module.upgrader().map(|f| f.args().to_vec())
        })
    }
}

impl ToTokens for CallFnItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let module_ident = &self.module_ident;
        let named_args = utils::ident::named_args();
        let new_env = new_wasm_env_expr();

        // The arguments of `init` or `upgrade` read from the call, if the module has that function.
        let forwarded_args = |args: &Option<Vec<FnArgIR>>| match args {
            Some(args) => {
                let inserts = args.iter().map(insert_arg_stmt);
                quote! {{
                    Some({
                        let mut #named_args = odra::casper_types::RuntimeArgs::new();
                        #(#inserts)*
                        #named_args
                    })
                }}
            }
            None => quote!(Option::<odra::casper_types::RuntimeArgs>::None)
        };
        let (read_args, install_args) = match self.kind {
            Target::Module => {
                let init_args = forwarded_args(&self.init_args);
                let upgrade_args = forwarded_args(&self.upgrade_args);
                (
                    quote! {
                        let is_upgrade = exec_env.get_named_arg::<bool>("odra_cfg_is_upgrade");
                        let #named_args = if is_upgrade { #upgrade_args } else { #init_args };
                    },
                    quote!(#named_args)
                )
            }
            Target::Factory => (quote!(), quote!(Option::<odra::casper_types::RuntimeArgs>::None))
        };

        tokens.extend(quote! {
            #[no_mangle]
            fn call() {
                let schemas = odra::casper_event_standard::Schemas(<#module_ident as odra::contract_def::HasEvents>::event_schemas());
                let exec_env = {
                    let env = #new_env;
                    let env_rc = Rc::new(env);
                    odra::ExecutionEnv::new(env_rc)
                };
                #read_args
                odra::odra_casper_wasm_env::host_functions::install_or_upgrade(
                    entry_points(),
                    schemas,
                    {
                        #[cfg(odra_contract_schema)]
                        let contract_schema = Some(include_str!(env!("ODRA_CONTRACT_SCHEMA_PATH")));
                        #[cfg(not(odra_contract_schema))]
                        let contract_schema: Option<&'static str> = None;
                        contract_schema
                    },
                    #install_args
                );
            }
        });
    }
}

/// Emits `#[no_mangle] fn xxx()`, the wasm export of one entry point: it runs the function
/// through the exec parts with a fresh wasm env and returns the result to the host.
pub(crate) struct NoMangleFnItem {
    fn_ident: Ident,
    /// `None` for an export only a factory's child runs: the factory itself reverts.
    exec_parts_mod_ident: Option<Ident>,
    execute_ident: Ident,
    returns_value: bool,
    /// A factory's child is installed by the factory, so `init` and `upgrade` see the factory as
    /// their caller unless the real caller is restored first.
    override_caller: bool,
    /// `factory_of = Child`: `init` / `upgrade` run the child's (`Child::<fn>()`) when the call
    /// carries the child kind argument.
    child_dispatch: Option<(syn::Path, Ident)>
}

impl NoMangleFnItem {
    pub(crate) fn new(func: &FnIR, exec_parts_mod_ident: &Ident, kind: Target) -> Self {
        Self {
            fn_ident: func.name(),
            exec_parts_mod_ident: Some(exec_parts_mod_ident.clone()),
            execute_ident: func.execute_name(),
            returns_value: !matches!(func.return_type(), syn::ReturnType::Default),
            override_caller: kind == Target::Factory
                && matches!(func.fn_type(), FnType::Constructor | FnType::Upgrader),
            child_dispatch: None
        }
    }

    fn with_child_dispatch(self, child: &syn::Path, child_fn: &str) -> Self {
        Self {
            child_dispatch: Some((child.clone(), format_ident!("{}", child_fn))),
            ..self
        }
    }

    /// An `init` or `upgrade` export of a factory that has no such function itself.
    fn child_only(name: &str, child: &syn::Path, child_fn: &str) -> Self {
        Self {
            fn_ident: format_ident!("{}", name),
            exec_parts_mod_ident: None,
            execute_ident: format_ident!("{}", name),
            returns_value: false,
            override_caller: false,
            child_dispatch: Some((child.clone(), format_ident!("{}", child_fn)))
        }
    }
}

impl ToTokens for NoMangleFnItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self {
            fn_ident,
            exec_parts_mod_ident,
            execute_ident,
            ..
        } = self;
        let result = utils::ident::result();
        let new_env = new_wasm_env_expr();

        let override_caller = self.override_caller.then(|| {
            quote!(odra::odra_casper_wasm_env::host_functions::override_factory_caller();)
        });
        let dispatch = self.child_dispatch.as_ref().map(|(child, child_fn)| {
            quote! {
                if odra::odra_casper_wasm_env::host_functions::child_kind_arg().is_some() {
                    #child::#child_fn();
                    return;
                }
            }
        });
        let Some(exec_parts_mod_ident) = exec_parts_mod_ident else {
            tokens.extend(quote! {
                #[no_mangle]
                fn #fn_ident() {
                    #dispatch
                    odra::odra_casper_wasm_env::host_functions::revert(
                        odra::prelude::ExecutionError::UnknownChild
                    );
                }
            });
            return;
        };
        let body = match self.returns_value {
            false => quote!(#exec_parts_mod_ident::#execute_ident(#new_env);),
            true => quote! {
                let #result = #exec_parts_mod_ident::#execute_ident(#new_env);
                odra::odra_casper_wasm_env::casper_contract::contract_api::runtime::ret(
                    odra::odra_casper_wasm_env::casper_contract::unwrap_or_revert::UnwrapOrRevert::unwrap_or_revert(
                        odra::casper_types::CLValue::from_t(#result)
                    )
                );
            }
        };

        tokens.extend(quote! {
            #[no_mangle]
            fn #fn_ident() {
                #dispatch
                #override_caller
                #body
            }
        });
    }
}

/// [installed_entry_point] behind the function's `#[cfg]`s.
pub(crate) fn gated_installed_entry_point(func: &FnIR) -> CfgGated<syn::Expr> {
    CfgGated::new(func, installed_entry_point(func))
}

/// The `EntryPoint` of a function as the installed contract declares it.
pub(crate) fn installed_entry_point(func: &FnIR) -> syn::Expr {
    let args = parameters(func);
    if func.is_constructor() {
        constructor_ep(args)
    } else if func.is_upgrader() {
        upgrader_ep(args)
    } else {
        regular_ep(
            func.name_str(),
            args,
            return_cl_type(func),
            func.is_payable(),
            func.is_non_reentrant()
        )
    }
}

/// The `EntryPoint` of a child function as its factory lists it: name, arguments and return
/// type only, enough for a host to build calls to the child without its code.
fn template_entry_point(func: &FnIR) -> syn::Expr {
    template_ep(func.name_str(), parameters(func), return_cl_type(func))
}

/// `vec![odra::args::parameter::<Ty>("name"), ..]` for the function's named arguments.
pub(crate) fn parameters(func: &FnIR) -> syn::Expr {
    let params = func
        .args()
        .iter()
        .map(|arg| new_parameter(arg.name_str(), arg.ty().clone()))
        .collect::<Vec<_>>();
    syn::parse_quote!(vec![#(#params),*])
}

/// The `CLType` of the function's return type, `()` when it has none.
pub(crate) fn return_cl_type(func: &FnIR) -> syn::Expr {
    match func.return_type() {
        syn::ReturnType::Default => unit_cl_type(),
        syn::ReturnType::Type(_, ty) => as_cl_type(&ty)
    }
}

/// Reads the argument from the call (`exec_env`) and puts it into `__odra_named_args`.
pub(crate) fn insert_arg_stmt(arg: &FnArgIR) -> syn::Stmt {
    let (name, ty) = arg.name_and_ty();
    let named_args = utils::ident::named_args();
    syn::parse_quote!(odra::args::EntrypointArgument::insert_runtime_arg(
        exec_env.get_named_arg::<#ty>(#name),
        #name,
        &mut #named_args
    );)
}

/// `WasmContractEnv::new_env()`, the env of one wasm call.
pub(crate) fn new_wasm_env_expr() -> syn::Expr {
    syn::parse_quote!(odra::odra_casper_wasm_env::WasmContractEnv::new_env())
}

// --- The `odra::entry_point::EntryPoint` variants -----------------------------------------------

pub(crate) fn constructor_ep(args_expr: syn::Expr) -> syn::Expr {
    parse_quote!(odra::entry_point::EntryPoint::Constructor {
        args: #args_expr
    })
}
pub(crate) fn upgrader_ep(args_expr: syn::Expr) -> syn::Expr {
    parse_quote!(odra::entry_point::EntryPoint::Upgrader {
        args: #args_expr
    })
}
pub(crate) fn regular_ep(
    name: String,
    args_expr: syn::Expr,
    ret_ty_expr: syn::Expr,
    is_payable: bool,
    is_non_reentrant: bool
) -> syn::Expr {
    parse_quote!(odra::entry_point::EntryPoint::Regular {
        name: #name,
        args: #args_expr,
        ret_ty: #ret_ty_expr,
        is_non_reentrant: #is_non_reentrant,
        is_payable: #is_payable
    })
}
pub(crate) fn factory_ep(args_expr: syn::Expr) -> syn::Expr {
    parse_quote!(odra::entry_point::EntryPoint::Factory {
        args: #args_expr,
    })
}
pub(crate) fn factory_upgrade_ep(args_expr: syn::Expr) -> syn::Expr {
    parse_quote!(odra::entry_point::EntryPoint::FactoryUpgrade {
        args: #args_expr,
    })
}
pub(crate) fn factory_batch_upgrade_ep() -> syn::Expr {
    parse_quote!(odra::entry_point::EntryPoint::FactoryBatchUpgrade)
}
pub(crate) fn template_ep(name: String, args_expr: syn::Expr, ret_ty_expr: syn::Expr) -> syn::Expr {
    parse_quote!(odra::entry_point::EntryPoint::Template {
        name: #name,
        args: #args_expr,
        ret_ty: #ret_ty_expr
    })
}

fn new_parameter(name: String, ty: syn::Type) -> syn::Expr {
    let ty = utils::ty::unreferenced_ty(&ty);

    parse_quote!(odra::args::parameter::<#ty>(#name))
}
fn as_cl_type(ty: &syn::Type) -> syn::Expr {
    let ty = utils::ty::unreferenced_ty(ty);
    let ty = utils::syn::as_casted_ty_stream(&ty, parse_quote!(odra::casper_types::CLTyped));
    parse_quote!(#ty::cl_type())
}
fn unit_cl_type() -> syn::Expr {
    parse_quote!(<() as odra::casper_types::CLTyped>::cl_type())
}

#[cfg(test)]
mod tests;
