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
        let client = codegen::client(&contract_schema);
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
        Access, Argument, CustomType, Entrypoint, NamedCLType, StorageKind, StructMember, Toolkit,
        Type, TypeName, UserError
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

    fn schema(contract_name: &str, type_name: &str) -> ContractSchema {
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
            types: vec![CustomType::Struct {
                name: TypeName(type_name.to_string()),
                description: None,
                members: vec![StructMember {
                    name: "value".to_string(),
                    description: None,
                    ty: Type(NamedCLType::U8)
                }]
            }],
            errors: vec![UserError {
                name: "Broken".to_string(),
                description: None,
                discriminant: 1
            }],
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

    fn write_schema(path: &Path, schema: &ContractSchema) {
        fs::write(path, serde_json::to_string(schema).unwrap()).unwrap();
    }

    #[test]
    fn code_for_one_schema_file() {
        let dir = temp_dir("one");
        let path = dir.join("flipper.json");
        let schema = schema("Flipper", "FlipperState");
        write_schema(&path, &schema);

        let code = code(&path).unwrap().to_string();

        let client = codegen::client(&schema).to_string();
        let types = codegen::types_def(schema.types.clone());
        assert!(code.starts_with(&codegen::imports().to_string()), "{code}");
        assert!(code.contains(&client), "{code}");
        assert!(code.contains(&types[0].to_string()), "{code}");
        // Records current behaviour that looks wrong: a single schema file gets no
        // `<Contract>Errors` enum, while a directory of schemas does.
        assert!(!code.contains("FlipperErrors"), "{code}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn code_for_a_directory_reads_only_json_files() {
        let dir = temp_dir("dir");
        let first = schema("Flipper", "FlipperState");
        let second = schema("Counter", "CounterState");
        write_schema(&dir.join("flipper.json"), &first);
        write_schema(&dir.join("counter.json"), &second);
        write_schema(&dir.join("ignored.txt"), &schema("Ignored", "IgnoredState"));
        write_schema(&dir.join("noext"), &schema("NoExt", "NoExtState"));

        let code = code(&dir).unwrap().to_string();

        assert!(code.starts_with(&codegen::imports().to_string()), "{code}");
        for schema in [&first, &second] {
            assert!(
                code.contains(&codegen::client(schema).to_string()),
                "{code}"
            );
            let errors = codegen::user_errors(&schema.contract_name, &schema.errors);
            assert!(code.contains(&errors.to_string()), "{code}");
            let types = codegen::types_def(schema.types.clone());
            assert!(code.contains(&types[0].to_string()), "{code}");
        }
        assert!(!code.contains("Ignored"), "{code}");
        assert!(!code.contains("NoExt"), "{code}");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Two schemas that share a type define it once.
    #[test]
    fn code_for_a_directory_defines_a_shared_type_once() {
        let dir = temp_dir("shared");
        write_schema(&dir.join("a.json"), &schema("A", "Shared"));
        write_schema(&dir.join("b.json"), &schema("B", "Shared"));

        let code = code(&dir).unwrap().to_string();

        assert_eq!(code.matches("pub struct Shared").count(), 1, "{code}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn code_reports_a_broken_schema() {
        let dir = temp_dir("broken");
        let path = dir.join("broken.json");
        fs::write(&path, "{ not json").unwrap();
        assert!(matches!(
            code(&path),
            Err(Error::SchemaDeserializationError(_))
        ));
        assert!(matches!(
            code(dir.join("missing.json")),
            Err(Error::IoError(_))
        ));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_puts_the_code_into_src_lib_rs() {
        let dir = temp_dir("write");
        fs::create_dir_all(dir.join("src")).unwrap();
        let code = quote::quote!(
            pub fn answer() -> u8 {
                42
            }
        );

        cmd::write(&dir, code.clone()).unwrap();

        assert_eq!(
            fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
            code.to_string()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
