use proc_macro2::Ident;
use quote::ToTokens;
use syn::{parse_quote, ImplItem};

use super::attr::{self, OdraAttrs};
use super::config::ModuleConfig;
use super::delegate::{Delegate, DelegatedFn};
use super::errors;
use super::function::{FnArgIR, FnIR, HostRefVersion, ImplContext};
use super::{generated_mod_ident, CONSTRUCTOR_NAME, UPGRADER_NAME};
use std::collections::{HashMap, HashSet};

/// The impl block `#[odra::module]` is applied to, or the trait `#[odra::external_contract]`
/// is. Built with every function validated, see [FnIR].
pub enum ModuleImplIR {
    Impl(ModuleIR),
    Trait(ModuleTraitIR)
}

impl ModuleImplIR {
    /// The IR of an impl block, with `attr` the arguments of the macro.
    pub fn try_new_impl(attr: &proc_macro2::TokenStream, code: syn::ItemImpl) -> syn::Result<Self> {
        let config = syn::parse2::<ModuleConfig>(attr.clone())?;
        errors::check_all(
            config
                .struct_only_args()
                .map(|(name, span)| Err(errors::module_arg_on_impl(name, *span)))
        )?;
        ModuleIR::try_new(code, config).map(Self::Impl)
    }

    /// The IR of an external contract trait, with `attr` the arguments of the macro, which takes
    /// none.
    pub fn try_new_trait(
        attr: &proc_macro2::TokenStream,
        code: syn::ItemTrait
    ) -> syn::Result<Self> {
        if !attr.is_empty() {
            return Err(errors::external_contract_with_args(attr));
        }
        ModuleTraitIR::try_new(code).map(Self::Trait)
    }
}

/// The IR from the macro's token streams, for the test mocks.
#[cfg(test)]
impl TryFrom<(&proc_macro2::TokenStream, &proc_macro2::TokenStream)> for ModuleImplIR {
    type Error = syn::Error;

    fn try_from(
        (attr, item): (&proc_macro2::TokenStream, &proc_macro2::TokenStream)
    ) -> Result<Self, Self::Error> {
        match syn::parse2::<syn::Item>(item.clone())? {
            syn::Item::Impl(code) => Self::try_new_impl(attr, code),
            syn::Item::Trait(code) => Self::try_new_trait(attr, code),
            other => Err(errors::external_contract_on_other_item(&other))
        }
    }
}

impl ModuleImplIR {
    /// The item as the user wrote it, less the `#[odra(..)]` attributes, plus the functions the
    /// `delegate!` blocks generate in place of those blocks.
    pub fn self_code(&self) -> proc_macro2::TokenStream {
        match self {
            ModuleImplIR::Impl(ir) => ir.self_code().into_token_stream(),
            ModuleImplIR::Trait(ir) => ir.self_code().into_token_stream()
        }
    }

    pub fn module_ident(&self) -> Ident {
        match self {
            ModuleImplIR::Impl(ir) => ir.ident.clone(),
            ModuleImplIR::Trait(ir) => ir.code.ident.clone()
        }
    }

    pub fn is_trait_impl(&self) -> bool {
        match self {
            ModuleImplIR::Impl(ir) => ir.code.trait_.is_some(),
            ModuleImplIR::Trait(_) => false
        }
    }

    /// `factory = on` on the impl block.
    pub fn is_factory(&self) -> bool {
        match self {
            ModuleImplIR::Impl(ir) => ir.config.factory,
            ModuleImplIR::Trait(_) => false
        }
    }

    /// `factory = SomeFactory` on the impl block: the factory the module is a child of.
    pub fn factory_parent(&self) -> Option<Ident> {
        match self {
            ModuleImplIR::Impl(ir) => ir.config.factory_parent.clone(),
            ModuleImplIR::Trait(_) => None
        }
    }

    /// `factory_of = Child` on the impl block: the child type of a factory with its own logic.
    pub fn factory_of(&self) -> Option<syn::Path> {
        match self {
            ModuleImplIR::Impl(ir) => ir.config.factory_of.clone(),
            ModuleImplIR::Trait(_) => None
        }
    }

    /// The trait of `impl Trait for Xxx`, as written (a path may be qualified).
    pub fn impl_trait_path(&self) -> Option<syn::Path> {
        match self {
            ModuleImplIR::Impl(ir) => ir.code.trait_.as_ref().map(|(_, path, _)| path.clone()),
            ModuleImplIR::Trait(_) => None
        }
    }

    pub fn module_str(&self) -> String {
        self.module_ident().to_string()
    }

    /// `<Module><suffix>`, spanned as the module ident.
    fn suffixed(&self, suffix: &str) -> Ident {
        let module_ident = self.module_ident();
        Ident::new(&format!("{module_ident}{suffix}"), module_ident.span())
    }

    fn parts_mod_ident(&self, part: &str) -> Ident {
        generated_mod_ident(&self.module_ident(), part)
    }

    pub fn host_ref_ident(&self) -> Ident {
        self.suffixed("HostRef")
    }

    pub fn contract_ref_ident(&self) -> Ident {
        self.suffixed("ContractRef")
    }

    pub fn factory_module_ident(&self) -> Ident {
        self.suffixed("Factory")
    }

    /// The module a factory impl stands for. `#[odra::factory]` sees only the `<Module>Factory`
    /// ident that [factory_module_ident](Self::factory_module_ident) made, so the suffix is
    /// stripped back; for any other module it is the module ident itself.
    pub fn child_module_ident(&self) -> Ident {
        let module_ident = self.module_ident();
        let module_str = module_ident.to_string();
        let child = module_str.strip_suffix("Factory").unwrap_or(&module_str);
        Ident::new(child, module_ident.span())
    }

    pub fn init_args_ident(&self) -> Ident {
        self.suffixed("InitArgs")
    }

    pub fn upgrade_args_ident(&self) -> Ident {
        self.suffixed("UpgradeArgs")
    }

    pub fn schema_mod_ident(&self) -> Ident {
        self.parts_mod_ident("schema")
    }

    pub fn test_parts_mod_ident(&self) -> Ident {
        self.parts_mod_ident("test_parts")
    }

    pub fn wasm_parts_mod_ident(&self) -> Ident {
        self.parts_mod_ident("wasm_parts")
    }

    pub fn exec_parts_mod_ident(&self) -> Ident {
        self.parts_mod_ident("exec_parts")
    }

    pub fn child_parts_mod_ident(&self) -> Ident {
        self.parts_mod_ident("child_parts")
    }

    pub fn child_wasm_parts_mod_ident(&self) -> Ident {
        self.parts_mod_ident("child_wasm_parts")
    }

    /// The functions that become entry points of the deployed contract: everything but the
    /// `#[odra(offchain)]` ones.
    pub fn onchain_functions(&self) -> Vec<&FnIR> {
        self.functions()
            .iter()
            .filter(|f| !f.is_offchain())
            .collect()
    }

    /// The `#[odra(offchain)]` functions: run on the host against the contract's state, never
    /// deployed.
    pub fn offchain_functions(&self) -> Vec<&FnIR> {
        self.functions()
            .iter()
            .filter(|f| f.is_offchain())
            .collect()
    }

    pub fn host_mut_ret_functions(&self) -> Vec<&FnIR> {
        self.functions()
            .iter()
            .filter(|f| f.has_no_ret_versions())
            .collect()
    }

    pub fn constructor(&self) -> Option<&FnIR> {
        self.functions()
            .iter()
            .find(|f| f.name_str() == CONSTRUCTOR_NAME)
    }

    pub fn factory_fn(&self) -> FnIR {
        let args = self.constructor_args();
        let factory_fn = parse_quote! {
            pub fn new_contract(&mut self, contract_name: odra::prelude::string::String, #args) -> (odra::prelude::Address, odra::casper_types::URef) {
            }
        };
        FnIR::unchecked(factory_fn)
    }

    pub fn factory_upgrade_fn(&self) -> FnIR {
        let args = self.upgrader_args();
        FnIR::unchecked(parse_quote! {
            pub fn upgrade_child_contract(&mut self, contract_name: odra::prelude::string::String, #args) {
            }
        })
    }

    pub fn factory_batch_upgrade_fn(&self) -> FnIR {
        FnIR::unchecked(parse_quote! {
            pub fn batch_upgrade_child_contract<T: Into<odra::casper_types::RuntimeArgs>>(&mut self, args: odra::prelude::BTreeMap<odra::prelude::string::String, T>) {
            }
        })
    }

    pub fn upgrader(&self) -> Option<&FnIR> {
        self.functions()
            .iter()
            .find(|f| f.name_str() == UPGRADER_NAME)
    }

    /// Every function of the item, validated when the IR was built: the public ones of a plain
    /// impl, all of a trait or trait impl, then the ones the `delegate!` blocks generate.
    pub fn functions(&self) -> &[FnIR] {
        match self {
            ModuleImplIR::Impl(ir) => &ir.functions,
            ModuleImplIR::Trait(ir) => &ir.functions
        }
    }

    fn constructor_args(&self) -> syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma> {
        self.constructor()
            .map(|fn_ir| fn_ir.args())
            .unwrap_or_default()
            .iter()
            .map(FnArgIR::raw)
            .collect::<syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>>()
    }

    fn upgrader_args(&self) -> syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma> {
        self.upgrader()
            .map(|fn_ir| fn_ir.args())
            .unwrap_or_default()
            .iter()
            .map(FnArgIR::raw)
            .collect::<syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>>()
    }
}

/// A plain or trait `impl` block of a module.
pub struct ModuleIR {
    code: syn::ItemImpl,
    /// The module: the last segment of the impl's self type, which is a path.
    ident: Ident,
    /// Boxed, as the impl variant would otherwise dwarf the trait one.
    config: Box<ModuleConfig>,
    functions: Vec<FnIR>
}

impl ModuleIR {
    fn try_new(code: syn::ItemImpl, config: ModuleConfig) -> syn::Result<Self> {
        let ctx = ImplContext {
            is_trait_impl: code.trait_.is_some(),
            is_factory: config.factory,
            is_factory_of: config.factory_of.is_some(),
            is_external_contract: false
        };
        Self::validate_shape(&code)?;
        let (ident, functions) = errors::both(
            Self::module_ident(&code.self_ty),
            Self::parse_functions(&code, ctx)
        )?;
        let trait_path = code.trait_.as_ref().map(|(_, path, _)| path);
        let functions = functions
            .into_iter()
            .map(|f| f.with_self_type(&code.self_ty, trait_path))
            .collect();
        Ok(Self {
            code,
            ident,
            config: Box::new(config),
            functions
        })
    }

    /// The impl block is for one concrete type, and `#[odra(..)]` sits on its functions only.
    fn validate_shape(code: &syn::ItemImpl) -> syn::Result<()> {
        let generics = (!code.generics.params.is_empty())
            .then(|| errors::generics_not_supported(&code.generics, "a module impl"));
        let where_clause = code
            .generics
            .where_clause
            .as_ref()
            .map(|w| errors::where_clause_not_supported(w, "a module impl"));
        let on_impl =
            odra_attrs(&code.attrs).map(|attr| errors::odra_attr_misplaced(attr, "the impl block"));
        let on_items = code.items.iter().flat_map(|item| {
            let (attrs, on) = match item {
                syn::ImplItem::Const(i) => (i.attrs.as_slice(), "an associated const"),
                syn::ImplItem::Type(i) => (i.attrs.as_slice(), "an associated type"),
                syn::ImplItem::Macro(i) => (i.attrs.as_slice(), "a macro call"),
                _ => (&[][..], "")
            };
            odra_attrs(attrs).map(move |attr| errors::odra_attr_misplaced(attr, on))
        });
        errors::check_all(
            generics
                .into_iter()
                .chain(where_clause)
                .chain(on_impl)
                .chain(on_items)
                .map(Err)
        )
    }

    fn module_ident(self_ty: &syn::Type) -> syn::Result<Ident> {
        match self_ty {
            syn::Type::Path(type_path) => type_path
                .path
                .segments
                .last()
                .map(|seg| seg.ident.clone())
                .ok_or_else(|| errors::impl_self_type_not_a_path(self_ty)),
            ty => Err(errors::impl_self_type_not_a_path(ty))
        }
    }

    pub(super) fn self_code(&self) -> syn::ItemImpl {
        let mut code = self.code.clone();
        // include delegated functions
        code.items.extend(
            self.functions
                .iter()
                .filter(|f| f.is_delegated())
                .filter_map(FnIR::raw_impl)
                .map(syn::ImplItem::Fn)
        );
        // remove odra attributes
        code.items.iter_mut().for_each(|item| {
            if let syn::ImplItem::Fn(func) = item {
                func.attrs = attr::other_attributes(func.attrs.clone());
            }
        });
        // remove inner odra macros
        code.items
            .retain(|item| !matches!(item, syn::ImplItem::Macro(_)));
        code
    }

    /// Is the function an entry point: public, or any function of a trait impl.
    fn is_entry_point(func: &syn::ImplItemFn, is_trait_impl: bool) -> bool {
        is_trait_impl || matches!(func.vis, syn::Visibility::Public(_))
    }

    /// A function that is not an entry point takes no `#[odra(..)]` attribute: the flags are
    /// applied by the generated entry point, so on a private function `non_reentrant` would
    /// guard nothing and `payable` accept nothing, without a word.
    fn validate_private_function(func: &syn::ImplItemFn) -> syn::Result<()> {
        let attrs = OdraAttrs::parse(&func.attrs)?;
        let fn_name = func.sig.ident.to_string();
        errors::check_all(
            attrs
                .each_attribute()
                .map(|(attr, flag)| Err(errors::odra_attr_on_private_fn(attr, flag, &fn_name)))
        )
    }

    fn parse_functions(code: &syn::ItemImpl, ctx: ImplContext) -> syn::Result<Vec<FnIR>> {
        let own_functions = code
            .items
            .iter()
            .filter_map(|item| match item {
                syn::ImplItem::Fn(func) => Some(func),
                _ => None
            })
            .filter_map(|func| {
                // Private functions of a plain impl are not entry points: only their
                // `#[odra(..)]` attributes are checked, not their names nor arguments.
                if Self::is_entry_point(func, ctx.is_trait_impl) {
                    Some(FnIR::try_new_impl(func.clone(), ctx))
                } else {
                    Self::validate_private_function(func).err().map(Err)
                }
            });
        let delegated_functions = Self::delegated_functions(code)?
            .into_iter()
            .map(|delegated| {
                FnIR::try_new_impl(delegated.function, ctx)
                    .map(|fn_ir| fn_ir.delegated_to(delegated.target, delegated.has_own_docs))
            });
        let functions = errors::collect_all(own_functions.chain(delegated_functions))?;
        // Two functions of one name, one of them delegated: the generated entry point would be
        // defined twice, which rustc reports on the macro rather than on the function.
        let mut names = HashSet::new();
        errors::check_all(functions.iter().map(|f| match names.insert(f.name_str()) {
            true => Ok(()),
            false => Err(errors::fn_defined_twice(&f.name()))
        }))?;
        validate_host_ref_names(&functions)?;
        Ok(functions)
    }

    fn delegated_functions(code: &syn::ItemImpl) -> syn::Result<Vec<DelegatedFn>> {
        let delegate_items = errors::collect_all(
            code.items
                .iter()
                .filter_map(|item| match item {
                    ImplItem::Macro(m) => Some(m),
                    _ => None
                })
                .map(|m| match m.mac.path.is_ident("delegate") {
                    true => syn::parse2::<Delegate>(m.mac.tokens.clone()),
                    false => Err(errors::macro_in_impl(&m.mac))
                })
        )?;

        Ok(delegate_items
            .into_iter()
            .flat_map(|delegate| delegate.functions)
            .collect())
    }
}

/// A trait describing a contract's entry points: `#[odra::module]` on a trait, or an
/// `#[odra::external_contract]`.
pub struct ModuleTraitIR {
    code: syn::ItemTrait,
    functions: Vec<FnIR>
}

impl ModuleTraitIR {
    fn try_new(code: syn::ItemTrait) -> syn::Result<Self> {
        Self::validate_shape(&code)?;
        let functions = errors::collect_all(code.items.iter().filter_map(|item| match item {
            syn::TraitItem::Fn(func) => Some(FnIR::try_from(func.clone())),
            _ => None
        }))?;
        validate_host_ref_names(&functions)?;
        Ok(Self { code, functions })
    }

    /// The trait lists the entry points of one contract: no generics, no supertraits, no
    /// associated items, and every function is a signature.
    fn validate_shape(code: &syn::ItemTrait) -> syn::Result<()> {
        let generics = (!code.generics.params.is_empty())
            .then(|| errors::generics_not_supported(&code.generics, "an external contract"));
        let where_clause = code
            .generics
            .where_clause
            .as_ref()
            .map(|w| errors::where_clause_not_supported(w, "an external contract"));
        let supertraits = code
            .supertraits
            .iter()
            .map(errors::external_contract_supertrait);
        let items = code.items.iter().filter_map(|item| match item {
            syn::TraitItem::Const(_) => Some(errors::external_contract_assoc_item(item, "const")),
            syn::TraitItem::Type(_) => Some(errors::external_contract_assoc_item(item, "type")),
            syn::TraitItem::Fn(func) => func.default.as_ref().map(|block| {
                errors::external_contract_fn_with_body(block, &func.sig.ident.to_string())
            }),
            // A trait function with a visibility (`pub fn`) is a `Verbatim` item to syn: the
            // `pub` is reported here, instead of rustc reporting it on the emitted trait.
            syn::TraitItem::Verbatim(tokens) => leading_visibility(tokens)
                .filter(|vis| !matches!(vis, syn::Visibility::Inherited))
                .map(|vis| errors::trait_fn_with_visibility(&vis)),
            _ => None
        });
        errors::check_all(
            generics
                .into_iter()
                .chain(where_clause)
                .chain(supertraits)
                .chain(items)
                .map(Err)
        )
    }

    pub fn self_code(&self) -> syn::ItemTrait {
        let mut code = self.code.clone();
        code.items.iter_mut().for_each(|item| {
            if let syn::TraitItem::Fn(func) = item {
                func.attrs = attr::other_attributes(func.attrs.clone());
            }
        });
        code
    }
}

/// No two functions get a host ref function of the same name: `transfer` gets `try_transfer`,
/// so an entry point `try_transfer` next to it would make the host ref define `try_transfer`
/// twice, an error rustc reports on the macro call rather than on the function. A function
/// whose own name is taken is reported; when only generated names meet (`try_swap` and
/// `swap_no_ret` both get `try_swap_no_ret`), the later of the two functions is. The names of
/// the functions are unique already.
fn validate_host_ref_names(functions: &[FnIR]) -> syn::Result<()> {
    let own_names: HashMap<String, &FnIR> = functions.iter().map(|f| (f.name_str(), f)).collect();
    let mut generated: HashMap<String, (&FnIR, HostRefVersion)> = HashMap::new();
    // One error per pair of functions: `transfer` and `try_transfer`, both mutating and
    // returning a value, also meet at `try_transfer_no_ret`.
    let mut reported: HashSet<(String, String)> = HashSet::new();
    let mut is_new_pair = |a: &FnIR, b: &FnIR| {
        let (a, b) = (a.name_str(), b.name_str());
        reported.insert(if a < b { (a, b) } else { (b, a) })
    };
    let mut errors = vec![];
    for f in functions {
        for (name, version) in f.host_ref_names() {
            if version == HostRefVersion::Own {
                continue;
            }
            let key = name.to_string();
            if let Some(taken) = own_names.get(&key) {
                if is_new_pair(taken, f) {
                    errors.push(errors::fn_name_taken_by_host_ref(taken, f, version));
                }
            } else if let Some((other, other_version)) = generated.get(&key) {
                if is_new_pair(other, f) {
                    errors.push(errors::host_ref_names_clash(
                        &name,
                        (other, *other_version),
                        (f, version)
                    ));
                }
            } else {
                generated.insert(key, (f, version));
            }
        }
    }
    errors::check_all(errors.into_iter().map(Err))
}

/// The `#[odra(..)]` attributes among `attrs`.
fn odra_attrs(attrs: &[syn::Attribute]) -> impl Iterator<Item = &syn::Attribute> {
    attrs.iter().filter(|attr| attr.path().is_ident("odra"))
}

/// The visibility `tokens` start with, whatever follows it.
fn leading_visibility(tokens: &proc_macro2::TokenStream) -> Option<syn::Visibility> {
    let parser = |input: syn::parse::ParseStream| {
        let vis = input.parse::<syn::Visibility>()?;
        input.parse::<proc_macro2::TokenStream>()?;
        Ok(vis)
    };
    syn::parse::Parser::parse2(parser, tokens.clone()).ok()
}
