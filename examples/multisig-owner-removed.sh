#!/usr/bin/env bash
# A multisig account whose owner key was removed (odra#727), on Casper TESTNET with your own keys.
# The account is the owner's; after step 0 the owner key is no longer one of its keys, and two
# co-signers (weight 1 each, deployment 2, key_management 2) send everything for it.
#
#   CHAIN=casper-test KEY_OWNER=owner.pem KEY_A=a.pem KEY_B=b.pem ./multisig-owner-removed.sh
#
# Use a FRESH, funded owner account: after step 0 the owner key alone can no longer use or change
# it, only KEY_A and KEY_B together. Run from examples/. Needs bash, cargo, cargo-odra >= 0.2.1
# (`cargo odra account`), curl, and the usual livenet variables: ODRA_CASPER_LIVENET_NODE_ADDRESS,
# ODRA_CASPER_LIVENET_EVENTS_URL, ODRA_CASPER_LIVENET_CHAIN_NAME and, for a CSPR.cloud node,
# CSPR_CLOUD_AUTH_TOKEN, from the environment or else from examples/.env (it prints which). CHAIN
# says which chain you mean: the script stops unless ODRA_CASPER_LIVENET_CHAIN_NAME and the node's
# own chain name (info_get_status) are that chain.
#
# Steps, each printing EXPECTED and the RESULT line it got:
#   0. the owner adds KEY_A and KEY_B (weight 1), sets deployment 2 and key_management 2 and
#      removes its own key, in one transaction; skipped when the account is already in that state
#      (SKIP_SETUP=1 skips it without looking);
#   a. only KEY_OWNER loaded: refused before anything is sent (weight 0 of 2);
#   b. KEY_A and KEY_B loaded: a contract is deployed and called, the owner does not sign;
#   c. KEY_OWNER, KEY_A and KEY_B loaded: the owner key is left out, the transfer executes;
#   d. only with STEP_D=1 and CSPR_CLOUD_AUTH_TOKEN: CSPR.cloud gets the transfer with no signature
#      at all, then KEY_A and KEY_B add theirs (examples/awaiting_unsigned.rs in odra-casper-signing).
# Optional: STEPS (default "a b c"), DEPLOY_GAS (motes, default 300 CSPR), CALL_GAS (default 5 CSPR), TARGET (default
# KEY_A's account), AMOUNT (motes, default 2.5 CSPR).
#
# Safety: keys are read only by the example binaries and never printed; nothing is sent to a
# chain other than casper-test or casper-net-1.
set -euo pipefail

: "${KEY_OWNER:?set KEY_OWNER to the owner key file}" "${KEY_A:?set KEY_A}" "${KEY_B:?set KEY_B}"
: "${CHAIN:?set CHAIN to the chain you mean, casper-test (or casper-net-1 for a local NCTL)}"
case "$CHAIN" in casper-test|casper-net-1) ;; *) echo "CHAIN=$CHAIN: only casper-test or casper-net-1"; exit 1 ;; esac
for tool in cargo sed curl; do command -v "$tool" >/dev/null || { echo "needs $tool"; exit 1; }; done
if [ -f .env ] && grep -qE '^[[:space:]]*(export[[:space:]]+)?ODRA_CASPER_LIVENET_KEY_[0-9]+=' .env; then
    # Odra reads .env as well and would add its extra keys to the ones each step loads.
    echo "examples/.env sets ODRA_CASPER_LIVENET_KEY_n: comment those lines out for this run"; exit 1
fi

# Each setting comes from the environment; only when it is not set there, from examples/.env
# (Odra and cargo-odra read .env the same way: it never overrides the environment). The value is
# exported, so every step uses the same one, and where it came from is printed.
setting() {
    local name="$1" value=""
    if [ -n "${!name:-}" ]; then
        echo "$name from the environment"
        SOURCES="$SOURCES $name=env"
        return
    fi
    if [ -f .env ]; then
        value="$(sed -n "s/^[[:space:]]*\(export[[:space:]]\{1,\}\)\{0,1\}$name=//p" .env | tail -n 1)"
        value="${value%\"}"; value="${value#\"}"; value="${value%\'}"; value="${value#\'}"
    fi
    if [ -n "$value" ]; then
        export "$name=$value"
        echo "$name from examples/.env"
        SOURCES="$SOURCES $name=.env"
    else
        echo "$name is not set"
    fi
}
SOURCES=""
setting ODRA_CASPER_LIVENET_NODE_ADDRESS
setting ODRA_CASPER_LIVENET_EVENTS_URL
setting ODRA_CASPER_LIVENET_CHAIN_NAME
setting CSPR_CLOUD_AUTH_TOKEN
: "${ODRA_CASPER_LIVENET_NODE_ADDRESS:?}" "${ODRA_CASPER_LIVENET_EVENTS_URL:?}" "${ODRA_CASPER_LIVENET_CHAIN_NAME:?}"
echo "node $ODRA_CASPER_LIVENET_NODE_ADDRESS, events $ODRA_CASPER_LIVENET_EVENTS_URL"
# The node and its event stream must be the same network: a transaction sent to one node and
# watched for on another's stream is never seen, and every step ends in a 120 s timeout.
case "$SOURCES" in
    *"ODRA_CASPER_LIVENET_NODE_ADDRESS=env"*"ODRA_CASPER_LIVENET_EVENTS_URL=.env"* | \
    *"ODRA_CASPER_LIVENET_NODE_ADDRESS=.env"*"ODRA_CASPER_LIVENET_EVENTS_URL=env"*)
        echo "The node address and the events URL come from different places (environment and"
        echo "examples/.env): set ODRA_CASPER_LIVENET_EVENTS_URL next to ODRA_CASPER_LIVENET_NODE_ADDRESS. Stopping."
        exit 1 ;;
esac
host_of() { printf '%s' "$1" | sed -E 's#^[a-z]+://##; s#[:/].*$##'; }
if [ "$(host_of "$ODRA_CASPER_LIVENET_NODE_ADDRESS")" != "$(host_of "$ODRA_CASPER_LIVENET_EVENTS_URL")" ]; then
    echo "warning: the node ($(host_of "$ODRA_CASPER_LIVENET_NODE_ADDRESS")) and the events URL"
    echo "($(host_of "$ODRA_CASPER_LIVENET_EVENTS_URL")) are different hosts: make sure the stream is that node's network."
fi
if [ "$ODRA_CASPER_LIVENET_CHAIN_NAME" != "$CHAIN" ]; then
    echo "ODRA_CASPER_LIVENET_CHAIN_NAME is $ODRA_CASPER_LIVENET_CHAIN_NAME, not CHAIN=$CHAIN. Stopping."; exit 1
fi
# The node must say the same: a wrong node address with the right chain name would still be wrong.
STATUS_BODY='{"jsonrpc":"2.0","id":1,"method":"info_get_status","params":[]}'
if [ -n "${CSPR_CLOUD_AUTH_TOKEN:-}" ]; then
    STATUS="$(curl -sS -H 'Content-Type: application/json' \
        -H @<(printf 'Authorization: %s\n' "$CSPR_CLOUD_AUTH_TOKEN") \
        --data "$STATUS_BODY" "$ODRA_CASPER_LIVENET_NODE_ADDRESS/rpc" || true)"
else
    STATUS="$(curl -sS -H 'Content-Type: application/json' --data "$STATUS_BODY" \
        "$ODRA_CASPER_LIVENET_NODE_ADDRESS/rpc" || true)"
fi
NODE_CHAIN="$(printf '%s' "$STATUS" | sed -n 's/.*"chainspec_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')"
if [ "$NODE_CHAIN" != "$CHAIN" ]; then
    echo "the node at $ODRA_CASPER_LIVENET_NODE_ADDRESS says its chain is '${NODE_CHAIN:-?}', not $CHAIN. Stopping."; exit 1
fi
echo "chain $CHAIN (CHAIN, ODRA_CASPER_LIVENET_CHAIN_NAME and the node agree)"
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
read -r PK_B HASH_B < <("$BIN" key "$KEY_B")
TARGET="${TARGET:-$HASH_A}"
echo "account $ACCOUNT"

# Runs the example as ACCOUNT with the given keys loaded (the first is the main one).
as_account() {
    local first="$1" second="${2:-}" third="${3:-}"
    shift 3
    env -u ODRA_CASPER_LIVENET_KEY_1 -u ODRA_CASPER_LIVENET_KEY_2 \
        ODRA_CASPER_LIVENET_ACCOUNT="$ACCOUNT" ODRA_CASPER_LIVENET_SECRET_KEY_PATH="$first" \
        ${second:+ODRA_CASPER_LIVENET_KEY_1="$second"} ${third:+ODRA_CASPER_LIVENET_KEY_2="$third"} \
        ODRA_LOG_LEVEL=debug "$BIN" "$@" 2>&1 \
        | grep -E "RESULT|deployed|caller|ERROR|\[TX\] Waiting for transaction|\[WATCHER\]" || true
}

# STEPS picks the steps to run (default "a b c"), e.g. STEPS=c SKIP_SETUP=1 for one more transfer.
step() { case " ${STEPS:-a b c} " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

# The account's keys and thresholds, as `cargo odra account info` prints them.
account_info() { cargo odra account info "$ACCOUNT" --secret-key "$KEY_A" 2>&1; }
# Weight of an account hash among the associated keys, empty when it is not one.
weight_of() {
    printf '%s\n' "$INFO" | sed -n "s/^[[:space:]]*$1[[:space:]]\{1,\}weight[[:space:]]\{1,\}\([0-9]\{1,\}\).*/\1/p" | head -n 1
}

if [ -z "${SKIP_SETUP:-}" ]; then
    echo; echo "=== 0. owner: add A and B (weight 1), deployment 2, key_management 2, remove own key"
    INFO="$(account_info)"
    OWNER_W="$(weight_of "$ACCOUNT")"; A_W="$(weight_of "$HASH_A")"; B_W="$(weight_of "$HASH_B")"
    if printf '%s' "$INFO" | grep -q "Thresholds: deployment 2, key_management 2" \
        && [ -z "$OWNER_W" ] && [ "$A_W" = 1 ] && [ "$B_W" = 1 ]; then
        echo "already set up: A and B weigh 1, thresholds 2/2, the owner key is removed; skipping step 0"
    elif [ -n "$OWNER_W" ] && [ -z "$A_W" ] && [ -z "$B_W" ]; then
        cargo odra account configure --set-key "$PK_A:1" --set-key "$PK_B:1" --remove-key "$PK_OWNER" \
            --deployment 2 --key-management 2 --secret-key "$KEY_OWNER" --yes
    else
        echo "$INFO"
        echo "The account is neither fresh (only the owner key) nor already set up (A and B weigh 1,"
        echo "thresholds 2/2, no owner key). Use a fresh owner account, or SKIP_SETUP=1 to run the steps"
        echo "on it as it is. Stopping."
        exit 1
    fi
fi
account_info

echo "Each transaction prints '[TX] Waiting for transaction <hash>' once the node has taken it; look"
echo "the hash up on testnet.cspr.live if a step times out."
if step a; then
echo; echo "=== a. only the owner key loaded"
echo "EXPECTED: refused before sending, the loaded keys weigh 0 of the 2"
as_account "$KEY_OWNER" "" "" transfer "$TARGET" "$AMOUNT"
fi

if step b; then
echo; echo "=== b. KEY_A and KEY_B loaded: deploy and call"
echo "EXPECTED: deployed, call executed; the owner does not sign"
as_account "$KEY_A" "$KEY_B" "" deploy-and-call "$DEPLOY_GAS" "$CALL_GAS"
fi

if step c; then
echo; echo "=== c. owner, KEY_A and KEY_B loaded: transfer"
echo "EXPECTED: transfer executed; the owner key is left out (its signature would be rejected)"
as_account "$KEY_OWNER" "$KEY_A" "$KEY_B" transfer "$TARGET" "$AMOUNT"
fi

if [ -n "${STEP_D:-}" ]; then
    echo; echo "=== d. CSPR.cloud: create with no signature, then A and B sign"
    echo "EXPECTED: unknown, this is what the step finds out"
    (cd ../odra-casper/signing && cargo run -q --example awaiting_unsigned -- \
        "$ACCOUNT" "$TARGET" "$AMOUNT" "$KEY_A" "$KEY_B")
fi
