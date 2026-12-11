//! A multisig account whose owner key was removed (odra#727): one step per run, driven by
//! `examples/multisig-owner-removed.sh`. It reads the usual `ODRA_CASPER_LIVENET_*` variables,
//! with `ODRA_CASPER_LIVENET_ACCOUNT` set to the account, and prints one `RESULT` line.
//!
//! ```text
//! multisig_owner_removed key <secret_key.pem>       # public key and account hash, no network
//! multisig_owner_removed transfer <account-hash-...> <motes>
//! multisig_owner_removed deploy-and-call <deploy gas> <call gas>   # gas in motes
//! ```
use std::str::FromStr;

use odra::casper_types::{AsymmetricType, PublicKey, SecretKey, U512};
use odra::host::Deployer;
use odra::prelude::*;
use odra_examples::features::storage::variable::{DogContract, DogContractInitArgs};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["key", path] => {
            // The secret key is read and never printed.
            let secret_key = SecretKey::from_file(path)
                .unwrap_or_else(|_| fail(&format!("cannot read the key {path}")));
            let public_key = PublicKey::from(&secret_key);
            println!(
                "{} {}",
                public_key.to_hex(),
                public_key.to_account_hash().to_formatted_string()
            );
        }
        ["transfer", to, motes] => {
            let to = Address::from_str(to).unwrap_or_else(|_| fail("the target is not an address"));
            let amount = U512::from_dec_str(motes).unwrap_or_else(|_| fail("bad amount"));
            let env = odra_casper_livenet_env::env();
            println!("caller {}", env.caller().to_formatted_string());
            match env.transfer(to, amount) {
                Ok(()) => println!("RESULT transfer executed"),
                Err(error) => println!("RESULT transfer failed: {error:?}")
            }
        }
        ["deploy-and-call", deploy_gas, call_gas] => {
            let deploy_gas: u64 = deploy_gas
                .parse()
                .unwrap_or_else(|_| fail("bad deploy gas"));
            let call_gas: u64 = call_gas.parse().unwrap_or_else(|_| fail("bad call gas"));
            let env = odra_casper_livenet_env::env();
            println!("caller {}", env.caller().to_formatted_string());
            env.set_gas(deploy_gas);
            let init_args = DogContractInitArgs {
                barks: true,
                weight: 10,
                name: String::from("Owner removed")
            };
            let mut dog = match DogContract::try_deploy(&env, init_args) {
                Ok(dog) => dog,
                Err(error) => {
                    println!("RESULT deploy failed: {error:?}");
                    return;
                }
            };
            println!("deployed {}", dog.address().to_formatted_string());
            env.set_gas(call_gas);
            match dog.try_rename(String::from("Signed by co-signers")) {
                Ok(()) => println!("RESULT deploy and call executed, name now {:?}", dog.name()),
                Err(error) => println!("RESULT call failed: {error:?}")
            }
        }
        _ => fail("usage: see the top of examples/bin/multisig_owner_removed.rs")
    }
}

fn fail(message: &str) -> ! {
    eprintln!("error: {message}");
    std::process::exit(2)
}
