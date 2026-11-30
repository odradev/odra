#![feature(box_patterns)]

use odra_schema::casper_contract_schema::ContractSchema;
use proc_macro2::TokenStream;
use std::{
    collections::HashSet,
    fs::{read_dir, read_to_string, DirEntry},
    path::Path
};

use crate::error::Result;

mod cmd;
mod codegen;
mod error;
mod types;

pub use error::Error;

pub fn generate_wasm_client_code<P: AsRef<Path>>(
    schema_path: P,
    working_directory: P
) -> Result<()> {
    let code = code(schema_path)?;
    cmd::write(&working_directory, code)?;
    cmd::fmt(&working_directory)?;
    cmd::build(&working_directory)?;
    Ok(())
}

fn code<P: AsRef<Path>>(schema_path: P) -> Result<TokenStream> {
    let imports = codegen::imports();

    let path = schema_path.as_ref();
    if path.is_dir() {
        // generate code for all schemas in the directory
        let mut clients = TokenStream::new();
        let mut types = HashSet::new();
        for entry in read_dir(path)? {
            let entry = entry?;
            if is_json_file(&entry) {
                let contract_schema = read_schema(entry.path())?;
                let client = codegen::client(&contract_schema);
                let user_errors =
                    codegen::user_errors(&contract_schema.contract_name, &contract_schema.errors);

                types.extend(contract_schema.types);
                clients.extend(client);
                clients.extend(user_errors);
            }
        }
        let types = codegen::types_def(types);

        Ok(quote::quote! {
            #imports

            #clients
            #(#types)*
        })
    } else {
        let contract_schema = read_schema(schema_path)?;
        let mut client = codegen::client(&contract_schema);
        client.extend(codegen::user_errors(
            &contract_schema.contract_name,
            &contract_schema.errors
        ));
        let types = codegen::types_def(contract_schema.types);

        Ok(quote::quote! {
            #imports

            #client
            #(#types)*
        })
    }
}

fn read_schema<P: AsRef<Path>>(schema_path: P) -> Result<ContractSchema> {
    let json = read_to_string(schema_path)?;
    let schema = serde_json::from_str::<ContractSchema>(&json)?;
    Ok(schema)
}

fn is_json_file(entry: &DirEntry) -> bool {
    entry
        .path()
        .extension()
        .map(|s| s == "json")
        .unwrap_or(false)
}

#[cfg(test)]
mod test {
    use super::*;
    use odra_schema::casper_contract_schema::{
        Access, Argument, Entrypoint, NamedCLType, StorageKind, Toolkit, Type, UserError
    };
    use std::{fs, path::PathBuf};

    /// A fresh, empty directory under the system temp dir.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "odra-wasm-client-builder-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn schema(contract_name: &str, errors: Vec<UserError>) -> ContractSchema {
        ContractSchema {
            casper_contract_schema_version: 1,
            toolchain: String::new(),
            toolkit: Toolkit {
                name: String::new(),
                version: String::new()
            },
            authors: vec![],
            repository: None,
            homepage: None,
            contract_name: contract_name.to_string(),
            contract_version: String::new(),
            types: vec![],
            errors,
            entry_points: vec![Entrypoint {
                name: "get_value".to_string(),
                description: None,
                is_mutable: false,
                is_payable: false,
                arguments: vec![Argument {
                    name: "key".to_string(),
                    description: None,
                    ty: Type(NamedCLType::String),
                    optional: false
                }],
                return_ty: Type(NamedCLType::U8),
                is_contract_context: true,
                access: Access::Public
            }],
            events: vec![],
            call: None,
            storage: StorageKind::Module { fields: vec![] }
        }
    }

    fn broken() -> UserError {
        UserError {
            name: "Broken".to_string(),
            description: None,
            discriminant: 1
        }
    }

    /// A single schema file and a directory with that file give the same contract code:
    /// the client and the `<Contract>Errors` enum (#794).
    #[test]
    fn one_schema_file_gets_its_errors_enum() {
        let dir = temp_dir("errors");
        let path = dir.join("flipper.json");
        let schema = schema("Flipper", vec![broken()]);
        fs::write(&path, serde_json::to_string(&schema).unwrap()).unwrap();

        let from_file = code(&path).unwrap().to_string();
        let from_dir = code(&dir).unwrap().to_string();
        fs::remove_dir_all(&dir).unwrap();

        let errors = codegen::user_errors("Flipper", &schema.errors).to_string();
        assert!(errors.contains("FlipperErrors"), "{errors}");
        assert!(from_file.contains(&errors), "{from_file}");
        assert_eq!(from_file, from_dir);
    }

    /// A contract without errors gets no enum: wasm-bindgen rejects an empty one (#665).
    #[test]
    fn one_schema_file_without_errors_gets_no_errors_enum() {
        let dir = temp_dir("no-errors");
        let path = dir.join("flipper.json");
        let schema = schema("Flipper", vec![]);
        fs::write(&path, serde_json::to_string(&schema).unwrap()).unwrap();

        let code = code(&path).unwrap().to_string();
        fs::remove_dir_all(&dir).unwrap();

        assert!(!code.contains("FlipperErrors"), "{code}");
        assert!(
            code.contains(&codegen::client(&schema).to_string()),
            "{code}"
        );
    }
}
