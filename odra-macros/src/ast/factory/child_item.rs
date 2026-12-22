use proc_macro2::{Ident, TokenStream};
use quote::{quote, quote_spanned, ToTokens};
use syn::spanned::Spanned;

use crate::{
    ast::{
        deployer_item::{init_args_struct, upgrade_args_struct, ArgsStructItem},
        parts_utils::{CfgGated, UsePreludeItem, UseSuperItem},
        wasm_parts::{gated_installed_entry_point, new_wasm_env_expr, NoMangleFnItem},
        Target
    },
    ir::{FnIR, ModuleImplIR, ModuleStructIR},
    utils
};

/// Emits what `#[odra::module(factory = SomeFactory)]` adds to the impl block of a factory's
/// child, nothing for other modules:
///
/// - `XxxInitArgs` / `XxxUpgradeArgs` outside the test parts, as the factory builds them in
///   wasm;
/// - `impl odra::factory::FactoryChild for Xxx`;
/// - `impl odra::factory::ChildOf<SomeFactory> for Xxx`, with the names of the entry points the
///   child adds to the factory's wasm, and a check that `SomeFactory` is the factory of `Xxx`;
/// - in wasm, the child's installed entry points (`__xxx_child_parts::entry_points`);
/// - in the factory's wasm (`odra_module = "SomeFactory"`), the child's exports but `init` and
///   `upgrade`, and `Xxx::__odra_child_init()` / `__odra_child_upgrade()` the factory's
///   `init` / `upgrade` exports run for the child.
pub struct FactoryChildItem {
    child: Option<ChildParts>
}

struct ChildParts {
    module_ident: Ident,
    factory: Ident,
    host_ref_ident: Ident,
    child_parts_mod_ident: Ident,
    child_wasm_mod_ident: Ident,
    exec_parts_mod_ident: Ident,
    init_args: Option<ArgsStructItem>,
    upgrade_args: Option<ArgsStructItem>,
    installed_entry_points: Vec<CfgGated<syn::Expr>>,
    exported_names: Vec<CfgGated<syn::LitStr>>,
    exports: Vec<CfgGated<NoMangleFnItem>>,
    init_execute: Option<Ident>,
    upgrade_execute: Option<Ident>
}

/// The functions a factory, or its child, exports from the factory's wasm under their own
/// names: the on-chain ones but `init` and `upgrade`, which the factory's `init` / `upgrade`
/// exports dispatch.
fn shared_export_fns(module: &ModuleImplIR) -> Vec<&FnIR> {
    module
        .onchain_functions()
        .into_iter()
        .filter(|f| !f.is_constructor() && !f.is_upgrader())
        .collect()
}

fn name_lit(func: &FnIR) -> syn::LitStr {
    syn::LitStr::new(&func.name_str(), func.name().span())
}

impl TryFrom<&ModuleImplIR> for FactoryChildItem {
    type Error = syn::Error;

    fn try_from(module: &ModuleImplIR) -> Result<Self, Self::Error> {
        let Some(factory) = module.factory_parent() else {
            return Ok(Self { child: None });
        };
        let module_ident = module.module_ident();
        let exec_parts_mod_ident = module.exec_parts_mod_ident();
        let exported = shared_export_fns(module);
        Ok(Self {
            child: Some(ChildParts {
                factory,
                host_ref_ident: module.host_ref_ident(),
                child_parts_mod_ident: module.child_parts_mod_ident(),
                child_wasm_mod_ident: module.child_wasm_parts_mod_ident(),
                init_args: init_args_struct(module),
                upgrade_args: upgrade_args_struct(module),
                installed_entry_points: module
                    .onchain_functions()
                    .into_iter()
                    .map(gated_installed_entry_point)
                    .collect(),
                exported_names: exported
                    .iter()
                    .map(|f| CfgGated::new(f, name_lit(f)))
                    .collect(),
                exports: exported
                    .iter()
                    .map(|f| {
                        CfgGated::new(
                            f,
                            NoMangleFnItem::new(f, &exec_parts_mod_ident, Target::Module)
                        )
                    })
                    .collect(),
                init_execute: module.constructor().map(|f| f.execute_name()),
                upgrade_execute: module.upgrader().map(|f| f.execute_name()),
                exec_parts_mod_ident,
                module_ident
            })
        })
    }
}

impl ToTokens for FactoryChildItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Some(child) = &self.child else {
            return;
        };
        let ChildParts {
            module_ident,
            factory,
            host_ref_ident,
            child_parts_mod_ident,
            child_wasm_mod_ident,
            exec_parts_mod_ident,
            init_args,
            upgrade_args,
            installed_entry_points,
            exported_names,
            exports,
            init_execute,
            upgrade_execute
        } = child;
        let kind = module_ident.to_string();
        let init_args_ty = match init_args {
            Some(item) => item.ident().to_token_stream(),
            None => quote!(odra::host::NoArgs)
        };
        let upgrade_args_ty = match upgrade_args {
            Some(item) => item.ident().to_token_stream(),
            None => quote!(odra::host::NoArgs)
        };
        let adds = installed_entry_points
            .iter()
            .map(|item| item.map(|ep| quote!(entry_points.add(#ep);)));
        let factory_cfg = utils::attr::odra_module(&factory.to_string());
        let new_env = new_wasm_env_expr();
        let run = |execute: &Option<Ident>| match execute {
            Some(execute) => quote!(#exec_parts_mod_ident::#execute(#new_env);),
            None => quote!()
        };
        let run_init = run(init_execute);
        let run_upgrade = run(upgrade_execute);
        let use_super = UseSuperItem;
        let use_prelude = UsePreludeItem;
        let factory_check = FactoryOfCheck {
            factory: factory.clone(),
            child: module_ident.clone()
        };

        tokens.extend(quote! {
            #init_args
            #upgrade_args

            impl odra::factory::FactoryChild for #module_ident {
                const KIND: &'static str = #kind;
                type InitArgs = #init_args_ty;
                type UpgradeArgs = #upgrade_args_ty;

                fn child_code() -> odra::factory::ChildCode {
                    #[cfg(not(target_arch = "wasm32"))]
                    return odra::factory::ChildCode::native(
                        #kind,
                        <#host_ref_ident as odra::host::EntryPointsCallerProvider>::entry_points_caller,
                        <#module_ident as odra::contract_def::HasEvents>::event_schemas
                    );
                    #[cfg(target_arch = "wasm32")]
                    return odra::factory::ChildCode::wasm(
                        #kind,
                        #child_parts_mod_ident::entry_points,
                        <#module_ident as odra::contract_def::HasEvents>::event_schemas,
                        odra::odra_casper_wasm_env::CHILD_INSTALLER
                    );
                }
            }

            impl odra::factory::ChildOf<#factory> for #module_ident {
                const ENTRY_POINT_NAMES: &'static [&'static str] = &[#(#exported_names),*];
            }

            #factory_check

            #[cfg(target_arch = "wasm32")]
            mod #child_parts_mod_ident {
                #use_super
                #use_prelude

                /// The child's entry points as installed.
                pub fn entry_points() -> odra::casper_types::EntryPoints {
                    use odra::entry_point::EntityEntryPointsExt;
                    let mut entry_points = odra::casper_types::EntryPoints::new();
                    #(#adds)*
                    entry_points
                }
            }

            #[allow(unexpected_cfgs)]
            const _: () = {
                #[cfg(target_arch = "wasm32")]
                #factory_cfg
                mod #child_wasm_mod_ident {
                    #use_super
                    #use_prelude

                    #(#exports)*
                }

                #[cfg(target_arch = "wasm32")]
                #factory_cfg
                impl #module_ident {
                    #[doc(hidden)]
                    #[inline]
                    pub fn __odra_child_init() {
                        #run_init
                    }

                    #[doc(hidden)]
                    #[inline]
                    pub fn __odra_child_upgrade() {
                        #run_upgrade
                    }
                }
            };
        });
    }
}

/// Emits what `#[odra::module(factory_of = Child)]` adds to the impl block of a factory, nothing
/// for other modules: `impl odra::factory::FactoryOf for Xxx`, which checks that `Child` names
/// `Xxx` as its factory, and, for every entry point of the factory but `init` and `upgrade`, a
/// compile-time check that the child has no entry point of the same name, as both export their
/// entry points from the factory's wasm.
pub struct FactoryOfItem {
    factory: Option<FactoryParts>
}

struct FactoryParts {
    module_ident: Ident,
    child: syn::Path,
    names: Vec<CfgGated<syn::LitStr>>
}

impl TryFrom<&ModuleImplIR> for FactoryOfItem {
    type Error = syn::Error;

    fn try_from(module: &ModuleImplIR) -> Result<Self, Self::Error> {
        let Some(child) = module.factory_of() else {
            return Ok(Self { factory: None });
        };
        Ok(Self {
            factory: Some(FactoryParts {
                module_ident: module.module_ident(),
                child,
                names: shared_export_fns(module)
                    .into_iter()
                    .map(|f| CfgGated::new(f, name_lit(f)))
                    .collect()
            })
        })
    }
}

impl ToTokens for FactoryOfItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Some(FactoryParts {
            module_ident,
            child,
            names
        }) = &self.factory
        else {
            return;
        };
        let child_str = child
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        let checks = names.iter().map(|gated| {
            gated.map(|name| {
                let message = format!(
                    "`{}` is an entry point of both the factory `{module_ident}` and its child \
                     `{child_str}`: rename one of them, the factory's wasm exports the entry \
                     points of both",
                    name.value()
                );
                quote_spanned! {name.span()=>
                    const _: () = ::core::assert!(
                        !odra::factory::contains_name(
                            <#child as odra::factory::ChildOf<#module_ident>>::ENTRY_POINT_NAMES,
                            #name
                        ),
                        #message
                    );
                }
            })
        });
        let impl_factory_of = quote_spanned! {child.span()=>
            impl odra::factory::FactoryOf for #module_ident {
                type Child = #child;
            }
        };
        tokens.extend(quote! {
            #impl_factory_of
            #(#checks)*
        });
    }
}

/// On the struct of a module: `factory = SomeFactory` checks that `SomeFactory` is a factory of
/// the module, `factory_of = Child` that the factory's impl block says `factory_of = Child` too.
/// Emits nothing for other modules.
pub struct FactoryLinkCheckItem {
    check: Option<TokenStream>
}

impl TryFrom<&ModuleStructIR> for FactoryLinkCheckItem {
    type Error = syn::Error;

    fn try_from(module: &ModuleStructIR) -> Result<Self, Self::Error> {
        let module_ident = module.module_ident();
        let check = match (module.factory_parent(), module.factory_of()) {
            (Some(factory), _) => Some(
                FactoryOfCheck {
                    factory,
                    child: module_ident
                }
                .into_token_stream()
            ),
            (None, Some(child)) => Some(quote_spanned! {child.span()=>
                const _: () = {
                    fn factory_of<F: odra::factory::FactoryOf<Child = #child>>() {}
                    let _ = factory_of::<#module_ident>;
                };
            }),
            (None, None) => None
        };
        Ok(Self { check })
    }
}

impl ToTokens for FactoryLinkCheckItem {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        tokens.extend(self.check.clone());
    }
}

/// A compile-time check that `factory` is a type, a factory with its own logic, and that its
/// child is `child`.
struct FactoryOfCheck {
    factory: Ident,
    child: Ident
}

impl ToTokens for FactoryOfCheck {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let Self { factory, child } = self;
        tokens.extend(quote_spanned! {factory.span()=>
            const _: () = {
                fn factory_of<F: odra::factory::FactoryOf<Child = #child>>() {}
                let _ = factory_of::<#factory>;
            };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{ModuleImplIR, ModuleStructIR};
    use crate::test_utils;
    use quote::quote;

    fn factory_impl() -> ModuleImplIR {
        let module = quote! {
            impl CounterFactory {
                pub fn init(&mut self) {}
                pub fn upgrade(&mut self) {}
                pub fn create(&mut self, name: String) -> Address {
                    self.counters.deploy(&name, NoArgs)
                }
                #[cfg(feature = "extra")]
                pub fn extra(&self) {}
                #[odra(offchain)]
                pub fn report(&self) {}
            }
        };
        let attr = quote!(factory_of = child::Counter);
        ModuleImplIR::try_from((&attr, &module)).unwrap()
    }

    fn child_impl() -> ModuleImplIR {
        let module = quote! {
            impl Counter {
                pub fn init(&mut self, value: u32) {}
                pub fn upgrade(&mut self) {}
                pub fn value(&self) -> u32 {
                    0
                }
                #[cfg(feature = "extra")]
                pub fn extra(&self) {}
            }
        };
        let attr = quote!(factory = CounterFactory);
        ModuleImplIR::try_from((&attr, &module)).unwrap()
    }

    #[test]
    fn factory_of_checks_every_shared_entry_point() {
        let item = FactoryOfItem::try_from(&factory_impl()).unwrap();
        let message = |name: &str| {
            format!(
                "`{name}` is an entry point of both the factory `CounterFactory` and its child \
                 `Counter`: rename one of them, the factory's wasm exports the entry points of \
                 both"
            )
        };
        let (create, extra) = (message("create"), message("extra"));
        let expected = quote! {
            impl odra::factory::FactoryOf for CounterFactory {
                type Child = child::Counter;
            }
            const _: () = ::core::assert!(
                !odra::factory::contains_name(
                    <child::Counter as odra::factory::ChildOf<CounterFactory>>::ENTRY_POINT_NAMES,
                    "create"
                ),
                #create
            );
            #[cfg(feature = "extra")]
            const _: () = ::core::assert!(
                !odra::factory::contains_name(
                    <child::Counter as odra::factory::ChildOf<CounterFactory>>::ENTRY_POINT_NAMES,
                    "extra"
                ),
                #extra
            );
        };
        test_utils::assert_eq(item, expected);
    }

    #[test]
    fn child_lists_its_shared_entry_points_and_checks_its_factory() {
        let item = FactoryChildItem::try_from(&child_impl()).unwrap();
        let tokens = item.to_token_stream().to_string();
        let child_of = quote! {
            impl odra::factory::ChildOf<CounterFactory> for Counter {
                const ENTRY_POINT_NAMES: &'static [&'static str] =
                    &["value", #[cfg(feature = "extra")] "extra"];
            }
            const _: () = {
                fn factory_of<F: odra::factory::FactoryOf<Child = Counter>>() {}
                let _ = factory_of::<CounterFactory>;
            };
        }
        .to_string();
        assert!(tokens.contains(&child_of), "{tokens}");
        assert!(tokens.contains("const KIND : & 'static str = \"Counter\""));
        assert!(tokens.contains("type InitArgs = CounterInitArgs"));
        assert!(tokens.contains("type UpgradeArgs = odra :: host :: NoArgs"));
    }

    #[test]
    fn other_modules_get_nothing() {
        let module = test_utils::mock::module_impl();
        assert!(FactoryChildItem::try_from(&module)
            .unwrap()
            .to_token_stream()
            .is_empty());
        assert!(FactoryOfItem::try_from(&module)
            .unwrap()
            .to_token_stream()
            .is_empty());
        let module = test_utils::mock::module_definition();
        assert!(FactoryLinkCheckItem::try_from(&module)
            .unwrap()
            .to_token_stream()
            .is_empty());
    }

    #[test]
    fn struct_checks_the_link() {
        let item = quote!(
            pub struct Counter {
                value: Var<u32>
            }
        );
        let child = ModuleStructIR::try_from((&quote!(factory = CounterFactory), &item)).unwrap();
        test_utils::assert_eq(
            FactoryLinkCheckItem::try_from(&child).unwrap(),
            quote! {
                const _: () = {
                    fn factory_of<F: odra::factory::FactoryOf<Child = Counter>>() {}
                    let _ = factory_of::<CounterFactory>;
                };
            }
        );
        let item = quote!(
            pub struct CounterFactory {
                counters: SubModule<Children<Counter>>
            }
        );
        let factory = ModuleStructIR::try_from((&quote!(factory_of = Counter), &item)).unwrap();
        test_utils::assert_eq(
            FactoryLinkCheckItem::try_from(&factory).unwrap(),
            quote! {
                const _: () = {
                    fn factory_of<F: odra::factory::FactoryOf<Child = Counter>>() {}
                    let _ = factory_of::<CounterFactory>;
                };
            }
        );
    }

    #[test]
    fn a_module_is_not_a_factory_and_a_child() {
        let item = quote!(
            pub struct Both {
                value: Var<u32>
            }
        );
        for attr in [
            quote!(factory = Parent, factory_of = Child),
            quote!(factory = on, factory_of = Child)
        ] {
            let error = ModuleStructIR::try_from((&attr, &item)).err().unwrap();
            assert!(error.to_string().contains("not both"), "{error}");
        }
    }
}
