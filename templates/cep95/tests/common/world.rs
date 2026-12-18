//! The world of a scenario: a fresh blockchain and the contracts under test. Every scenario
//! starts with a new one, so scenarios never see each other's state.
use odra::host::HostEnv;
use odra::prelude::*;
use odra_bdd::bdd_env::BDDEnv;
use odra_modules::access::errors::Error as OwnableError;
use odra_modules::cep95::Error;
use std::fmt::{Debug, Formatter};
use {{project-name}}::token::MyTokenHostRef;

#[derive(cucumber::World)]
#[world(init = Self::new)]
pub struct TestWorld {
    /// The test environment: accounts by name, the caller, CSPR balances.
    pub bdd: BDDEnv,
    /// How the last `tries to ...` step ended, for `Then it fails with ...`.
    pub last_result: Option<OdraResult<()>>,
    /// The token, deployed by a `Given` step.
    pub token: Option<MyTokenHostRef>,
}

impl TestWorld {
    fn new() -> Self {
        Self {
            // `odra_test::env()` is OdraVM, or CasperVM under `cargo odra test -b casper`.
            bdd: BDDEnv::new(odra_test::env()),
            last_result: None,
            token: None,
        }
    }

    pub fn env(&self) -> &HostEnv {
        self.bdd.env()
    }

    pub fn token(&mut self) -> &mut MyTokenHostRef {
        self.token
            .as_mut()
            .expect("no token: the scenario must start with `Given MyToken is deployed ...`")
    }

    /// Keeps the outcome of a call that is allowed to fail (`token.try_mint(..)`).
    pub fn record<T>(&mut self, result: OdraResult<T>) {
        self.last_result = Some(result.map(|_| ()));
    }

    /// The error a feature file names in `Then it fails with <Name>`.
    pub fn error(name: &str) -> OdraError {
        match name {
            "CallerNotTheOwner" => OwnableError::CallerNotTheOwner.into(),
            "NotAnOwnerOrApproved" => Error::NotAnOwnerOrApproved.into(),
            other => panic!("unknown error name in a feature file: {other}"),
        }
    }
}

impl Debug for TestWorld {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "TestWorld")
    }
}
