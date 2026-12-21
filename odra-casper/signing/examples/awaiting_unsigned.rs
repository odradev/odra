//! CSPR.cloud with no local signature (odra#727, step d of `examples/multisig-owner-removed.sh`):
//! a native transfer from `<account>` is created on CSPR.cloud with **no** approval, then two
//! co-signers add theirs, and CSPR.cloud should send it once their weight reaches `deployment`.
//! Casper testnet only. Keys are read from the files and never printed; the token comes from
//! `CSPR_CLOUD_AUTH_TOKEN` and is never printed either.
//!
//! ```text
//! cargo run --example awaiting_unsigned -- <account-hash-...> <target account-hash-...> <motes> <key_a.pem> <key_b.pem>
//! ```
use std::{path::Path, time::Duration};

use casper_types::{account::AccountHash, InitiatorAddr, SecretKey, TimeDiff, Timestamp, U512};
use odra_casper_signing::{
    build::{unsigned_transfer_v1, Header},
    cspr_cloud::CsprCloudTransport,
    sign, SigningTransport
};

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("error: {message}");
    std::process::exit(2)
}

fn key(path: &str) -> SecretKey {
    SecretKey::from_file(Path::new(path))
        .unwrap_or_else(|_| fail(format!("cannot read the key {path}")))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [account, target, motes, key_a, key_b] = args.as_slice() else {
        fail("usage: see the top of examples/awaiting_unsigned.rs")
    };
    let account = AccountHash::from_formatted_str(account)
        .unwrap_or_else(|_| fail("the account must be account-hash-..."));
    let target = AccountHash::from_formatted_str(target)
        .unwrap_or_else(|_| fail("the target must be account-hash-..."));
    let amount = U512::from_dec_str(motes).unwrap_or_else(|_| fail("bad amount"));
    let (key_a, key_b) = (key(key_a), key(key_b));
    let token = std::env::var("CSPR_CLOUD_AUTH_TOKEN")
        .unwrap_or_else(|_| fail("set CSPR_CLOUD_AUTH_TOKEN"));
    let mut transport =
        CsprCloudTransport::for_chain("casper-test", token).unwrap_or_else(|error| fail(error));
    if let Ok(node) = std::env::var("NODE") {
        transport = transport.with_node(node);
    }

    let unsigned = unsigned_transfer_v1(
        Header {
            chain_name: String::from("casper-test"),
            timestamp: Timestamp::now(),
            ttl: TimeDiff::from_seconds(30 * 60),
            payment: 100_000_000
        },
        InitiatorAddr::AccountHash(account),
        target,
        amount,
        None
    )
    .unwrap_or_else(|error| fail(error));
    let hash = unsigned.hash();
    println!(
        "transaction {hash}, approvals {}",
        unsigned.approvals().len()
    );

    match transport.publish(&unsigned) {
        Ok(()) => println!("RESULT create with no approval: accepted"),
        Err(error) => {
            println!("RESULT create with no approval: refused: {error}");
            return;
        }
    }
    match transport.fetch(&hash) {
        Ok(fetched) => println!("fetched, approvals {}", fetched.approvals().len()),
        Err(error) => println!("fetch failed: {error}")
    }
    for (name, key) in [("A", &key_a), ("B", &key_b)] {
        match transport.add_approval(&hash, sign(&unsigned, key)) {
            Ok(()) => println!("approval {name}: added"),
            Err(error) => {
                println!("RESULT approval {name}: refused: {error}");
                return;
            }
        }
    }
    match transport.wait_for_execution(&hash, Duration::from_secs(300)) {
        Ok(execution) => println!("RESULT executed: {execution:?}"),
        Err(error) => println!("RESULT not executed: {error}")
    }
}
