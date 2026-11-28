//! Runs `odra_bdd::run` on the feature files in `tests/bdd`. `run` exits the process when a
//! scenario fails, so each case runs in a child copy of this binary and the parent checks its
//! exit status.

use std::{
    future::Future,
    pin::Pin,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll}
};

use cucumber::{given, then, when, World};
use odra::casper_types::{U256, U512};
use odra_bdd::types::{account::Account, cspr::CSPRAmount, u256::U256Param};

/// The feature path a child runs; the parent sets it.
const FEATURE_VAR: &str = "ODRA_BDD_TEST_FEATURE";

#[derive(World, Debug, Default)]
struct CounterWorld {
    counter: u32
}

#[given(expr = "the counter is {int}")]
fn counter_is(world: &mut CounterWorld, value: u32) {
    world.counter = value;
}

#[when(expr = "I add {int}")]
fn add(world: &mut CounterWorld, value: u32) {
    world.counter += value;
}

#[then(expr = "the counter is {int}")]
fn counter_should_be(world: &mut CounterWorld, value: u32) {
    assert_eq!(world.counter, value);
}

odra_bdd::token_amount!(
    /// A token with 6 decimals.
    Tokens, "tokens", 6
);

#[then(expr = "{account} is account {int}")]
fn account_is(_world: &mut CounterWorld, account: Account, id: usize) {
    assert_eq!(account.account_id(), id);
}

#[then(expr = "{cspr_amount} is {int} motes")]
fn cspr_is(_world: &mut CounterWorld, amount: CSPRAmount, motes: u64) {
    assert_eq!(amount.amount(), U512::from(motes));
}

#[then(expr = "{tokens} tokens are {int} base units")]
fn tokens_are(_world: &mut CounterWorld, amount: Tokens, units: u64) {
    assert_eq!(amount.amount(), U256::from(units));
}

#[then(expr = "{token_amount} is the number {int}")]
fn number_is(_world: &mut CounterWorld, number: U256Param<0>, value: u64) {
    assert_eq!(number.as_u256(), U256::from(value));
}

/// Scenarios in their turn step at the same time.
static IN_TURN: AtomicUsize = AtomicUsize::new(0);

#[when("I take a turn")]
async fn take_a_turn(_world: &mut CounterWorld) {
    let others = IN_TURN.fetch_add(1, Ordering::SeqCst);
    YieldOnce(false).await;
    YieldOnce(false).await;
    IN_TURN.fetch_sub(1, Ordering::SeqCst);
    assert_eq!(others, 0, "another scenario was taking its turn");
}

/// Gives other futures a chance to run once.
struct YieldOnce(bool);

impl Future for YieldOnce {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            Poll::Ready(())
        } else {
            self.0 = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

/// Runs `path` with `odra_bdd::run` in a child, with `args` as the arguments of `cargo test`.
fn run(path: &str, args: &[&str]) -> bool {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(args)
        .env(FEATURE_VAR, path)
        .output()
        .unwrap();
    output.status.success()
}

fn check(name: &str, path: &str, args: &[&str], passes: bool, failures: &mut Vec<String>) {
    let passed = run(path, args);
    let verdict = if passed == passes { "ok" } else { "FAILED" };
    println!("test {name} ... {verdict}");
    if passed != passes {
        failures.push(format!(
            "{name}: expected the run to pass: {passes}, it passed: {passed}"
        ));
    }
}

fn main() {
    if let Ok(path) = std::env::var(FEATURE_VAR) {
        // Exits the process with a failure if a scenario failed, returns if all passed.
        odra_bdd::run::<CounterWorld>(&path);
        return;
    }

    let mut failures = Vec::new();
    let cases: [(&str, &str, &[&str], bool); 11] = [
        ("passing_steps_pass", "tests/bdd/pass", &[], true),
        ("parameters_read_their_text", "tests/bdd/params", &[], true),
        ("a_failing_step_fails_the_run", "tests/bdd/fail", &[], false),
        (
            "an_undefined_step_fails_the_run",
            "tests/bdd/undefined",
            &[],
            false
        ),
        ("scenarios_run_one_at_a_time", "tests/bdd/turns", &[], true),
        (
            "a_file_path_runs_that_file",
            "tests/bdd/mixed/counting.feature",
            &[],
            true
        ),
        (
            "without_a_filter_every_scenario_runs",
            "tests/bdd/mixed",
            &["--nocapture"],
            false
        ),
        (
            "a_scenario_name_filter_selects_it",
            "tests/bdd/mixed",
            &["wrong"],
            false
        ),
        (
            "a_feature_name_filter_selects_it",
            "tests/bdd/mixed",
            &["Broken"],
            false
        ),
        (
            "a_filter_leaves_the_other_scenarios_out",
            "tests/bdd/mixed",
            &["adding one"],
            true
        ),
        (
            "libtest_options_are_not_a_filter",
            "tests/bdd/mixed",
            &["--test-threads", "1", "--nocapture", "Counting"],
            true
        )
    ];
    for (name, path, args, passes) in cases {
        check(name, path, args, passes, &mut failures);
    }
    if !failures.is_empty() {
        panic!(
            "{} case(s) failed:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}
