use proc_macro2::{Group, Span, TokenStream, TokenTree};
use quote::{quote, ToTokens};
use syn::parse_quote;

pub fn function_typed_args(sig: &syn::Signature) -> Vec<syn::PatType> {
    sig.inputs
        .iter()
        .filter_map(|arg| match arg {
            syn::FnArg::Typed(pat_type) => Some(pat_type.clone()),
            _ => None
        })
        .collect()
}

pub fn receiver_arg(sig: &syn::Signature) -> Option<syn::Receiver> {
    sig.inputs.iter().find_map(|arg| match arg {
        syn::FnArg::Receiver(receiver) => Some(receiver.clone()),
        _ => None
    })
}

pub fn visibility_pub() -> syn::Visibility {
    parse_quote!(pub)
}

pub fn visibility_default() -> syn::Visibility {
    parse_quote!()
}

pub fn docs_attrs(attrs: &[syn::Attribute]) -> Vec<syn::Attribute> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("doc"))
        .cloned()
        .collect()
}

/// Joins every doc-comment line into a single description, trimming each line.
///
/// `///` doc comments are often wrapped across several lines; using only the first one truncates
/// the description, so all lines are folded into one space-separated sentence. Blank lines
/// (paragraph breaks) are dropped, otherwise they would leave a double space in the description.
pub fn docs_description(docs: &[String]) -> String {
    docs.iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn string_docs(attrs: &[syn::Attribute]) -> Vec<String> {
    let attrs = docs_attrs(attrs);

    let mut docs = Vec::new();
    for attr in attrs {
        if let syn::Meta::NameValue(nv) = &attr.meta {
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(str),
                ..
            }) = &nv.value
            {
                docs.push(str.value());
            }
        }
    }
    docs
}

// A path like <Option::<U256> as odra::casper_types::CLTyped>
pub fn as_casted_ty_stream(ty: &syn::Type, as_ty: syn::Type) -> TokenStream {
    let ty = match ty {
        syn::Type::Path(type_path) => {
            let mut segments: syn::punctuated::Punctuated<syn::PathSegment, syn::Token![::]> =
                type_path.path.segments.clone();
            // the syntax <Option<U256> as odra::casper_types::CLTyped>::cl_type() is invalid
            // it should be <Option::<U256> as odra::casper_types::CLTyped>::cl_type()
            if let Some(ps) = segments.first_mut() {
                if let syn::PathArguments::AngleBracketed(ab) = &ps.arguments {
                    let generic_arg: syn::AngleBracketedGenericArguments = parse_quote!(::#ab);
                    ps.arguments = syn::PathArguments::AngleBracketed(generic_arg);
                }
            }
            syn::Type::Path(syn::TypePath {
                path: syn::Path {
                    leading_colon: None,
                    segments
                },
                ..type_path.clone()
            })
        }
        _ => ty.clone()
    };

    parse_quote!(<#ty as #as_ty>)
}

pub fn is_ref(ty: &syn::Type) -> bool {
    matches!(ty, syn::Type::Reference(_))
}

/// The tokens with every `Self` replaced by `self_ty`, the type of the impl block they come from,
/// so they mean the same in the code generated outside that block (a contract ref's impl, where
/// `Self` is the ref). `Self` at the start of a path (`Self::LEN`) becomes `<Module>::LEN`, or
/// `<Module as Trait>::LEN` in an `impl Trait for Module`. Each replacement is spanned as the
/// `Self` it replaces, so an error about the type points at the user's code.
pub fn replace_self(
    tokens: TokenStream,
    self_ty: &syn::Type,
    trait_path: Option<&syn::Path>
) -> TokenStream {
    let mut tokens = tokens.into_iter().peekable();
    let mut result = TokenStream::new();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Ident(ident) if ident == "Self" => {
                let starts_path =
                    matches!(tokens.peek(), Some(TokenTree::Punct(p)) if p.as_char() == ':');
                let replacement = match (starts_path, trait_path) {
                    (true, Some(trait_path)) => quote!(<#self_ty as #trait_path>),
                    (true, None) => quote!(<#self_ty>),
                    (false, _) => self_ty.to_token_stream()
                };
                result.extend(respan(replacement, ident.span()));
            }
            TokenTree::Group(group) => {
                let stream = replace_self(group.stream(), self_ty, trait_path);
                let mut replaced = Group::new(group.delimiter(), stream);
                replaced.set_span(group.span());
                result.extend([TokenTree::Group(replaced)]);
            }
            token => result.extend([token])
        }
    }
    result
}

fn respan(tokens: TokenStream, span: Span) -> TokenStream {
    tokens
        .into_iter()
        .map(|token| match token {
            TokenTree::Group(group) => {
                let mut respanned = Group::new(group.delimiter(), respan(group.stream(), span));
                respanned.set_span(span);
                TokenTree::Group(respanned)
            }
            mut token => {
                token.set_span(span);
                token
            }
        })
        .collect()
}

/// Does the type mention `Self` anywhere, also inside a macro call.
pub fn mentions_self(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Ident(ident) => ident == "Self",
        TokenTree::Group(group) => mentions_self(group.stream()),
        _ => false
    })
}

#[cfg(test)]
mod tests {
    use super::{docs_description, mentions_self, replace_self};
    use quote::{quote, ToTokens};

    #[test]
    fn docs_description_joins_lines_with_a_single_space() {
        let docs = vec![" First line. ".to_string(), "Second line.".to_string()];
        assert_eq!(docs_description(&docs), "First line. Second line.");
    }

    #[test]
    fn docs_description_drops_blank_lines() {
        let docs = vec![
            " First paragraph.".to_string(),
            "".to_string(),
            " Second paragraph.".to_string(),
            "   ".to_string(),
            "".to_string(),
            " Third paragraph.".to_string(),
        ];
        assert_eq!(
            docs_description(&docs),
            "First paragraph. Second paragraph. Third paragraph."
        );
    }

    #[test]
    fn replace_self_names_the_module() {
        let module: syn::Type = syn::parse_quote!(Token);
        let ty: syn::Type = syn::parse_quote!(Option<(Self, Vec<Self>)>);
        let replaced = replace_self(ty.to_token_stream(), &module, None);
        assert_eq!(
            replaced.to_string(),
            quote!(Option<(Token, Vec<Token>)>).to_string()
        );
    }

    #[test]
    fn replace_self_qualifies_a_path() {
        let module: syn::Type = syn::parse_quote!(crate::Token);
        let ty: syn::Type = syn::parse_quote!([u8; Self::LEN]);
        let replaced = replace_self(ty.to_token_stream(), &module, None);
        assert_eq!(
            replaced.to_string(),
            quote!([u8; <crate::Token>::LEN]).to_string()
        );

        let store: syn::Path = syn::parse_quote!(traits::Store);
        let ty: syn::Type = syn::parse_quote!(Option<Self::Value>);
        let replaced = replace_self(ty.to_token_stream(), &module, Some(&store));
        let expected: syn::Type = syn::parse_quote!(Option<<crate::Token as traits::Store>::Value>);
        assert_eq!(syn::parse2::<syn::Type>(replaced).unwrap(), expected);
    }

    #[test]
    fn replace_self_keeps_other_idents() {
        let module: syn::Type = syn::parse_quote!(Token);
        let ty: syn::Type = syn::parse_quote!(SelfType<self_ty::X>);
        let replaced = replace_self(ty.to_token_stream(), &module, None);
        assert_eq!(replaced.to_string(), ty.to_token_stream().to_string());
    }

    #[test]
    fn mentions_self_looks_into_groups() {
        assert!(mentions_self(quote!(Option<Self>)));
        assert!(mentions_self(quote!([u8; Self::LEN])));
        assert!(mentions_self(quote!(my_type!(Self))));
        assert!(!mentions_self(quote!(Option<SelfType>)));
    }
}
