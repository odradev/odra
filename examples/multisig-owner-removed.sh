#!/usr/bin/env bash
# A multisig account whose owner key was removed (odra#727), on Casper TESTNET with your own keys.
# The account is the owner's; after step 0 the owner key is no longer one of its keys, and two
# co-signers (weight 1 each, deployment 2, key_management 2) send everything for it.
#
#   KEY_OWNER=owner.pem KEY_A=a.pem KEY_B=b.pem ./multisig-owner-removed.sh
#
# Use a FRESH, funded owner account: after step 0 the owner key alone can no longer use or change
# it, only KEY_A and KEY_B together. Run from examples/. Needs bash, cargo, cargo-odra >= 0.2.1
# (`cargo odra account`) and the usual livenet variables, from .env or the environment:
# ODRA_CASPER_LIVENET_NODE_ADDRESS, ODRA_CASPER_LIVENET_EVENTS_URL, ODRA_CASPER_LIVENET_CHAIN_NAME
# (casper-test; casper-net-1 for a local NCTL), and CSPR_CLOUD_AUTH_TOKEN for a CSPR.cloud node.
#
# Steps, each printing EXPECTED and the RESULT line it got:
#   0. the owner adds KEY_A and KEY_B (weight 1), sets deployment 2 and key_management 2 and
#      removes its own key, in one transaction (SKIP_SETUP=1 skips it on a second run);
#   a. only KEY_OWNER loaded: refused before anything is sent (weight 0 of 2);
#   b. KEY_A and KEY_B loaded: a contract is deployed and called, the owner does not sign;
#   c. KEY_OWNER, KEY_A and KEY_B loaded: the owner key is left out, the transfer executes;
#   d. only with STEP_D=1 and CSPR_CLOUD_AUTH_TOKEN: CSPR.cloud gets the transfer with no signature
#      at all, then KEY_A and KEY_B add theirs (examples/awaiting_unsigned.rs in odra-casper-signing).
# Optional: DEPLOY_GAS (motes, default 300 CSPR), CALL_GAS (default 5 CSPR), TARGET (default
# KEY_A's account), AMOUNT (motes, default 2.5 CSPR).
#
# Safety: keys are read only by the example binaries and never printed; nothing is sent to a
# chain other than casper-test or casper-net-1.
set -euo pipefail

: "${KEY_OWNER:?set KEY_OWNER to the owner key file}" "${KEY_A:?set KEY_A}" "${KEY_B:?set KEY_B}"
for tool in cargo sed; do command -v "$tool" >/dev/null || { echo "needs $tool"; exit 1; }; done
if [ -f .env ]; then
    # Odra reads .env as well and would add its extra keys to the ones each step loads.
    if grep -qE '^[[:space:]]*(export[[:space:]]+)?ODRA_CASPER_LIVENET_KEY_[0-9]+=' .env; then
        echo ".env sets ODRA_CASPER_LIVENET_KEY_n: comment those lines out for this run"; exit 1
    fi
    set -a; . ./.env; set +a
fi
: "${ODRA_CASPER_LIVENET_NODE_ADDRESS:?}" "${ODRA_CASPER_LIVENET_EVENTS_URL:?}"
CHAIN="${ODRA_CASPER_LIVENET_CHAIN_NAME:?}"
case "$CHAIN" in casper-test|casper-net-1) ;; *) echo "chain $CHAIN: only casper-test or casper-net-1"; exit 1 ;; esac
cargo odra account --help >/dev/null 2>&1 || { echo "needs cargo-odra >= 0.2.1 (cargo odra account)"; exit 1; }

DEPLOY_GAS="${DEPLOY_GAS:-300000000000}"
CALL_GAS="${CALL_GAS:-5000000000}"
AMOUNT="${AMOUNT:-2500000000}"

cargo odra build -c DogContract
cargo build -q --bin multisig_owner_removed --features livenet
TARGET_DIR="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
BIN="$TARGET_DIR/debug/multisig_owner_removed"
read -r PK_OWNER ACCOUNT < <("$BIN" key "$KEY_OWNER")
read -r PK_A HASH_A < <("$BIN" key "$KEY_A")
read -r PK_B _ < <("$BIN" key "$KEY_B")
TARGET="${TARGET:-$HASH_A}"
echo "chain $CHAIN, account $ACCOUNT"

# Runs the example as ACCOUNT with the given keys loaded (the first is the main one).
as_account() {
    local first="$1" second="${2:-}" third="${3:-}"
    shift 3
    env -u ODRA_CASPER_LIVENET_KEY_1 -u ODRA_CASPER_LIVENET_KEY_2 \
        ODRA_CASPER_LIVENET_ACCOUNT="$ACCOUNT" ODRA_CASPER_LIVENET_SECRET_KEY_PATH="$first" \
        ${second:+ODRA_CASPER_LIVENET_KEY_1="$second"} ${third:+ODRA_CASPER_LIVENET_KEY_2="$third"} \
        "$BIN" "$@" 2>&1 | grep -E "RESULT|deployed|caller|ERROR" || true
}

if [ -z "${SKIP_SETUP:-}" ]; then
    echo; echo "=== 0. owner: add A and B (weight 1), deployment 2, key_management 2, remove own key"
    cargo odra account configure --set-key "$PK_A:1" --set-key "$PK_B:1" --remove-key "$PK_OWNER" \
        --deployment 2 --key-management 2 --secret-key "$KEY_OWNER" --yes
fi
cargo odra account info "$ACCOUNT" --secret-key "$KEY_A"

echo; echo "=== a. only the owner key loaded"
echo "EXPECTED: refused before sending, the loaded keys weigh 0 of the 2"
as_account "$KEY_OWNER" "" "" transfer "$TARGET" "$AMOUNT"

echo; echo "=== b. KEY_A and KEY_B loaded: deploy and call"
echo "EXPECTED: deployed, call executed; the owner does not sign"
as_account "$KEY_A" "$KEY_B" "" deploy-and-call "$DEPLOY_GAS" "$CALL_GAS"

echo; echo "=== c. owner, KEY_A and KEY_B loaded: transfer"
echo "EXPECTED: transfer executed; the owner key is left out (its signature would be rejected)"
as_account "$KEY_OWNER" "$KEY_A" "$KEY_B" transfer "$TARGET" "$AMOUNT"

if [ -n "${STEP_D:-}" ]; then
    echo; echo "=== d. CSPR.cloud: create with no signature, then A and B sign"
    echo "EXPECTED: unknown, this is what the step finds out"
    (cd ../odra-casper/signing && cargo run -q --example awaiting_unsigned -- \
        "$ACCOUNT" "$TARGET" "$AMOUNT" "$KEY_A" "$KEY_B")
fi
