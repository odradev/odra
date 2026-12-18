//! Runs the scenarios of `tests/features/`: the contract described in sentences.
//!
//! `cargo odra test` runs them after the unit tests, on the backend it selects (`-b casper`).
//! `cargo test --test bdd -- "allowance"` runs only the scenarios whose name, or whose
//! feature's name, contains that text.

// The step macros register the steps with `inventory` 0.3, whose code tests `target_os = "qnx"`, a
// value newer compilers no longer list.
#![allow(unexpected_cfgs)]

mod common;
mod steps;

fn main() {
    // Fails the run when a step fails or has no definition.
    odra_bdd::run::<common::world::TestWorld>("tests/features");
}
