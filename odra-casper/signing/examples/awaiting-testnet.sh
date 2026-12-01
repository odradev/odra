#!/usr/bin/env bash
# Probe of the CSPR.cloud awaiting deploy API on Casper TESTNET, for odra#726: does it take a
# TransactionV1 (and in which body), does it collect approvals for it, and does it send the
# transaction by itself once the approvals reach the threshold?
#
#   KEY_1=path/to/key1.pem KEY_2=path/to/key2.pem CSPR_CLOUD_AUTH_TOKEN=... ./examples/awaiting-testnet.sh
#
# Same account as examples/multisig-testnet.sh: KEY_1 is the account's own key, KEY_2 one of its
# associated keys, deployment >= 2, both keys weigh 1. For each kind (deploy, then v1) it:
#   1. builds a transfer of AMOUNT from KEY_1's account to TARGET and signs it with KEY_1 only;
#   2. POST /awaiting-deploys (a V1: /awaiting-transactions, Ihor: "replace deploys with
#      transactions"; undocumented, V1_PATH overrides it), trying the candidate bodies one by one
#      until one is accepted;
#   3. GET <path>/<hash>;
#   4. POST <path>/<hash>/approvals with KEY_2's signature;
#   5. polls GET and the node for up to WAIT seconds: if the node finds the transaction, the API
#      sent it by itself (auto-submit).
# It never sends the transaction to the node itself, so without auto-submit nothing moves.
#
# Optional: API (default https://api.testnet.cspr.cloud), NODE (default
# https://node.testnet.casper.network/rpc, read only), TARGET (default KEY_2's account),
# AMOUNT in motes (default 2500000000), WAIT in seconds (default 180), KINDS (default "deploy v1").
#
# KINDS=diag: why a V1 comes back "awaiting transaction expired". It only POSTs creates, each
# signed by KEY_1 alone and never approved, so nothing can be sent: (1) a Deploy whose header
# has no timestamp and ttl: if that is also "expired", the API reads the expiry from
# deploy.header, which a V1 does not have; (2) a V1 with a Deploy-like header {timestamp, ttl}
# copied from its payload: if the error changes, the API parses the V1 as a Deploy.
#
# Safety: keys are read only by the example binary and never printed. The token goes to curl
# through a file descriptor, never on a command line, and only to API. It stops unless the
# node says its chain is casper-test. Output: HTTP codes, hashes, public keys, API responses.
# Run from odra-casper/signing.
set -euo pipefail

API="${API:-https://api.testnet.cspr.cloud}"
NODE="${NODE:-https://node.testnet.casper.network/rpc}"
AMOUNT="${AMOUNT:-2500000000}"
WAIT="${WAIT:-180}"
KINDS="${KINDS:-deploy v1}"
: "${KEY_1:?set KEY_1 to the account key file}" "${KEY_2:?set KEY_2 to an associated key file}"
: "${CSPR_CLOUD_AUTH_TOKEN:?set CSPR_CLOUD_AUTH_TOKEN to a CSPR.cloud testnet token}"
for tool in curl jq cargo; do command -v "$tool" >/dev/null || { echo "needs $tool"; exit 1; }; done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
cargo build -q --example multisig_testnet
BIN="$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)/debug/examples/multisig_testnet"

rpc() { # method, params JSON; the public node, no token
    curl -sS -H 'Content-Type: application/json' \
        --data "$(jq -nc --arg m "$1" --argjson p "$2" '{jsonrpc:"2.0",id:1,method:$m,params:$p}')" "$NODE"
}

api() { # method, path, [body file]; prints "<http code> <body>"
    local out="$WORK/response" code
    local args=(-sS -o "$out" -w '%{http_code}' -X "$1" -H 'Accept: application/json'
        -H @<(printf 'Authorization: %s\n' "$CSPR_CLOUD_AUTH_TOKEN"))
    [ $# -ge 3 ] && args+=(-H 'Content-Type: application/json' --data-binary "@$3")
    code="$(curl "${args[@]}" "$API$2" || true)"
    echo "$code $(head -c 1500 "$out" 2>/dev/null)"
}

show() { # "<code> <body>": the code, then the body as JSON if it is JSON
    echo "  HTTP ${1%% *}"
    local body="${1#* }"
    jq . <<<"$body" 2>/dev/null | sed 's/^/  /' || echo "  $body"
}

CHAIN="$(rpc info_get_status '[]' | jq -r '.result.chainspec_name')"
if [ "$CHAIN" != "casper-test" ]; then
    echo "The node at $NODE says its chain is '$CHAIN', not casper-test. Stopping."; exit 1
fi
echo "node: $NODE (casper-test), api: $API"

PK1="$("$BIN" public-key "$KEY_1")"; PK2="$("$BIN" public-key "$KEY_2")"
ACCOUNT_JSON="$WORK/account.json"
rpc state_get_account_info "$(jq -nc --arg k "$PK1" '{account_identifier:$k,block_identifier:null}')" \
    | jq '.result.account' > "$ACCOUNT_JSON"
echo "account:"; jq -c '{account_hash, associated_keys, action_thresholds}' "$ACCOUNT_JSON"
H2="$(rpc state_get_account_info "$(jq -nc --arg k "$PK2" '{account_identifier:$k,block_identifier:null}')" | jq -r '.result.account.account_hash // empty')"
TARGET="${TARGET:-$H2}"
[ -n "$TARGET" ] || { echo "KEY_2 has no account on testnet; set TARGET=account-hash-..."; exit 1; }
if [ "$(jq -r '.action_thresholds.deployment' "$ACCOUNT_JSON")" -lt 2 ]; then
    echo "The account needs deployment >= 2 (see examples/multisig-testnet.sh)."; exit 1
fi

if [ "$KINDS" = diag ]; then
    for KIND in deploy v1; do
        "$BIN" build-transfer "$KIND" "$PK1" "$TARGET" "$AMOUNT" "$WORK/$KIND.json" >/dev/null
        "$BIN" sign "$WORK/$KIND.json" "$KEY_1" > "$WORK/$KIND.sig1"
        "$BIN" merge "$WORK/$KIND.json" "$WORK/$KIND.one.json" "$WORK/$KIND.sig1" >/dev/null
    done
    jq '{deploy: (.Deploy | del(.header.timestamp, .header.ttl))}' "$WORK/deploy.one.json" > "$WORK/d1"
    jq '{deploy: (.Version1 + {header: {timestamp: .Version1.payload.timestamp, ttl: .Version1.payload.ttl}})}' \
        "$WORK/v1.one.json" > "$WORK/d2"
    echo "--- diag 1: POST /awaiting-deploys, Deploy without header.timestamp and header.ttl"
    show "$(api POST /awaiting-deploys "$WORK/d1")"
    echo "--- diag 2: POST /awaiting-deploys, {deploy: V1 + header {timestamp, ttl}}"
    show "$(api POST /awaiting-deploys "$WORK/d2")"
    exit 0
fi

for KIND in $KINDS; do
    echo; echo "=== $KIND ==="
    TX="$WORK/$KIND.json"
    "$BIN" build-transfer "$KIND" "$PK1" "$TARGET" "$AMOUNT" "$TX" >/dev/null
    "$BIN" sign "$TX" "$KEY_1" > "$WORK/sig1"
    "$BIN" sign "$TX" "$KEY_2" > "$WORK/sig2"
    IFS=: read -r _ _ HASH _ _ < "$WORK/sig1"   # odra-sig:<kind>:<hash hex>:<signer>:<signature>
    "$BIN" merge "$TX" "$WORK/one.json" "$WORK/sig1" >/dev/null
    echo "hash: $HASH"

    if [ "$KIND" = deploy ]; then EP=/awaiting-deploys; else EP="${V1_PATH:-/awaiting-transactions}"; fi
    # Candidate bodies for the create call. Deploy: the documented one first. V1: undocumented.
    if [ "$KIND" = deploy ]; then
        jq '{deploy: .Deploy}' "$WORK/one.json" > "$WORK/b1"
        jq '.Deploy' "$WORK/one.json" > "$WORK/b2"
        BODIES="b1:{deploy:<Deploy>} b2:<Deploy>"
    else
        # On /awaiting-deploys every V1 body came back "awaiting transaction expired".
        jq '{transaction: .Version1}' "$WORK/one.json" > "$WORK/b1"
        jq '{transaction: .}' "$WORK/one.json" > "$WORK/b2"
        jq '.Version1' "$WORK/one.json" > "$WORK/b3"
        BODIES="b1:{transaction:<V1>} b2:{transaction:{Version1:<V1>}} b3:<V1>"
    fi
    ACCEPTED=""
    for entry in $BODIES; do
        echo "--- POST $EP, body ${entry#*:}"
        R="$(api POST "$EP" "$WORK/${entry%%:*}")"; show "$R"
        case "${R%% *}" in 2*) ACCEPTED="${entry#*:}"; break ;; esac
    done
    if [ -z "$ACCEPTED" ]; then echo "RESULT $KIND: no body accepted"; continue; fi

    echo "--- GET $EP/$HASH"
    show "$(api GET "$EP/$HASH")"

    IFS=: read -r _ _ _ SIGNER SIGNATURE < "$WORK/sig2"
    jq -n --arg s "$SIGNER" --arg g "$SIGNATURE" '{signer:$s, signature:$g}' > "$WORK/approval"
    echo "--- POST $EP/$HASH/approvals (KEY_2)"
    R="$(api POST "$EP/$HASH/approvals" "$WORK/approval")"; show "$R"

    if [ "$KIND" = deploy ]; then TX_KIND=Deploy; else TX_KIND=Version1; fi
    # The params in a variable, the jq filter in single quotes: bash 3.2 (macOS) mangles a
    # double-quoted filter nested in $(...) inside "$(...)".
    TX_PARAMS="$(jq -nc --arg h "$HASH" --arg k "$TX_KIND" '{transaction_hash: {($k): $h}, finalized_approvals: false}')"
    SUBMITTED=""
    for _ in $(seq 1 $((WAIT / 10))); do
        sleep 10
        NODE_R="$(rpc info_get_transaction "$TX_PARAMS")"
        if jq -e '.result' <<<"$NODE_R" >/dev/null; then SUBMITTED=yes; break; fi
    done
    echo "--- GET $EP/$HASH after the approval"
    show "$(api GET "$EP/$HASH")"
    if [ -n "$SUBMITTED" ]; then
        for _ in $(seq 1 30); do
            jq -e '.result.execution_info.execution_result' <<<"$NODE_R" >/dev/null && break
            sleep 10
            NODE_R="$(rpc info_get_transaction "$TX_PARAMS")"
        done
        echo "--- node:"
        jq -c '{approvals: (.result.transaction | .. | objects | select(has("approvals")) | .approvals | length),
                execution: (.result.execution_info.execution_result // null | if . then to_entries[0].value | {error_message, consumed} else null end)}' \
            <<<"$NODE_R" 2>/dev/null | head -1
        echo "RESULT $KIND: body $ACCEPTED accepted, approval added, AUTO-SUBMIT: yes"
    else
        echo "RESULT $KIND: body $ACCEPTED accepted, approval $(case "${R%% *}" in 2*) echo added;; *) echo REJECTED;; esac), AUTO-SUBMIT: not within ${WAIT}s"
    fi
done
