//! The world of a scenario: a fresh blockchain and the contracts under test. Every scenario
//! starts with a new one, so scenarios never see each other's state.
use odra::host::HostEnv;
use odra::prelude::*;
use odra_bdd::bdd_env::BDDEnv;
use std::fmt::{Debug, Formatter};
use {{project-name}}::flipper::FlipperHostRef;

#[derive(cucumber::World)]
#[world(init = Self::new)]
pub struct TestWorld {
    /// The test environment: accounts by name, the caller, CSPR balances.
    pub bdd: BDDEnv,
    /// How the last `tries to ...` step ended, for `Then it fails with ...`.
    pub last_result: Option<OdraResult<()>>,
    /// The flipper, deployed by a `Given` step. Each contract under test gets a field like it.
    pub flipper: Option<FlipperHostRef>,
}

impl TestWorld {
    fn new() -> Self {
        Self {
            // `odra_test::env()` is OdraVM, or CasperVM under `cargo odra test -b casper`.
            bdd: BDDEnv::new(odra_test::env()),
            last_result: None,
            flipper: None,
        }
    }

    pub fn env(&self) -> &HostEnv {
        self.bdd.env()
    }

    pub fn flipper(&mut self) -> &mut FlipperHostRef {
        self.flipper
            .as_mut()
            .expect("no flipper: the scenario must start with `Given Flipper is deployed`")
    }

    /// Keeps the outcome of a call that is allowed to fail (`contract.try_bid(..)`).
    pub fn record<T>(&mut self, result: OdraResult<T>) {
        self.last_result = Some(result.map(|_| ()));
    }

    /// The error a feature file names in `Then it fails with <Name>`. Flipper has no errors;
    /// a contract that has some maps each name to one:
    ///     match name {
    ///         "BidTooLow" => Error::BidTooLow.into(),
    ///         other => panic!("unknown error name in a feature file: {other}"),
    ///     }
    pub fn error(name: &str) -> OdraError {
        panic!("unknown error name in a feature file: {name}")
    }
}

impl Debug for TestWorld {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "TestWorld")
    }
}
