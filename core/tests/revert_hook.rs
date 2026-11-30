//! The revert hook in a process of its own: the hook it replaces is the one this test sets.

use odra_core::host::revert_hook::{install, mark_revert};
use std::panic::{catch_unwind, PanicHookInfo};
use std::sync::atomic::{AtomicU32, Ordering};

static PREVIOUS_HOOK_CALLS: AtomicU32 = AtomicU32::new(0);
static REPORTER_CALLS: AtomicU32 = AtomicU32::new(0);

fn declines(_: &PanicHookInfo<'_>) -> bool {
    REPORTER_CALLS.fetch_add(1, Ordering::SeqCst);
    false
}

fn accepts(_: &PanicHookInfo<'_>) -> bool {
    REPORTER_CALLS.fetch_add(1, Ordering::SeqCst);
    true
}

#[test]
fn a_panic_the_reporter_declines_goes_to_the_previous_hook() {
    std::panic::set_hook(Box::new(|_| {
        PREVIOUS_HOOK_CALLS.fetch_add(1, Ordering::SeqCst);
    }));
    install();

    mark_revert(accepts);
    assert!(catch_unwind(|| panic!("reported")).is_err());
    assert_eq!(REPORTER_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(PREVIOUS_HOOK_CALLS.load(Ordering::SeqCst), 0);

    mark_revert(declines);
    assert!(catch_unwind(|| panic!("declined")).is_err());
    assert_eq!(REPORTER_CALLS.load(Ordering::SeqCst), 2);
    assert_eq!(PREVIOUS_HOOK_CALLS.load(Ordering::SeqCst), 1);
}
