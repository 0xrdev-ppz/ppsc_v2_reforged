#!/usr/bin/env bash
#
# Deploy all four Pool Party programs to Solana devnet.
#
# Prerequisites:
#   1. Solana CLI installed and configured for devnet
#      (`solana config set --url https://api.devnet.solana.com`).
#   2. Deployer keypair set as the active CLI keypair, funded with >= 10 SOL
#      (`solana balance` to check; `solana airdrop 5` if needed).
#   3. .so files produced by `./scripts/docker-build.sh` or `anchor build`
#      (artifacts under `target/deploy/`).
#   4. Per-program keypairs at `target/deploy/<name>-keypair.json` produced
#      by `anchor keys sync` (run before the build step).
#
# After a successful run, this script:
#   - Deploys all four programs to devnet.
#   - Prints each Program ID + deploy tx signature + Explorer URL inline.
#   - Appends D1-D4 entry templates to documents/plans/devnet-deployments.md.
#
# macOS-compatible bash 3.2 — no associative arrays, no fancy features.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SOLANA_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
REPO_ROOT="$(cd "${SOLANA_DIR}/../.." && pwd)"
cd "${SOLANA_DIR}"

PROGRAMS=("mandate" "shares" "position_nft" "vault")

echo "==> Pre-flight checks"
echo "    CLI:       $(solana --version)"
echo "    Cluster:   $(solana config get | grep 'RPC URL' | awk '{print $3}')"
echo "    Keypair:   $(solana config get | grep 'Keypair' | awk '{print $3}')"
echo "    Deployer:  $(solana address)"
echo "    Balance:   $(solana balance)"
echo ""

RPC=$(solana config get | grep 'RPC URL' | awk '{print $3}')
if [[ "${RPC}" != *"devnet"* ]]; then
    echo "REFUSING: cluster does not look like devnet (RPC=${RPC})."
    exit 1
fi

echo "==> Verifying build artifacts"
for prog in "${PROGRAMS[@]}"; do
    so="target/deploy/${prog}.so"
    kp="target/deploy/${prog}-keypair.json"
    if [[ ! -f "${so}" ]]; then
        echo "MISSING: ${so} — run anchor build (or ./scripts/docker-build.sh) first."
        exit 1
    fi
    if [[ ! -f "${kp}" ]]; then
        echo "MISSING: ${kp} — run \`anchor keys sync\` first."
        exit 1
    fi
    echo "    ${prog}: $(ls -lh "${so}" | awk '{print $5}'), keypair $(solana-keygen pubkey "${kp}")"
done
echo ""

TODAY=$(date +%Y-%m-%d)
GIT_SHA=$(cd "${REPO_ROOT}" && git rev-parse --short HEAD)
ANCHOR_VER=$(grep '^anchor_version' Anchor.toml | head -1 | cut -d'"' -f2)
SOLANA_VER=$(solana --version | awk '{print $2}')

DEPLOYMENTS_MD="${REPO_ROOT}/documents/plans/devnet-deployments.md"
{
    echo ""
    echo "<!-- Auto-appended by scripts/devnet-deploy.sh on ${TODAY} -->"
} >> "${DEPLOYMENTS_MD}"

D_IDX=1
for prog in "${PROGRAMS[@]}"; do
    so="target/deploy/${prog}.so"
    kp="target/deploy/${prog}-keypair.json"
    program_id=$(solana-keygen pubkey "${kp}")

    echo "==> [${D_IDX}/4] Deploying ${prog} (${program_id})"
    output=$(solana program deploy --program-id "${kp}" "${so}" 2>&1)
    echo "${output}"

    # `solana program deploy` output format:
    #   Program Id: <id>
    #   Signature: <sig>
    sig=$(echo "${output}" | awk '/Signature:/ {print $2}' | head -1)
    if [[ -z "${sig}" ]]; then
        # Fallback — some versions just print the tx hash without "Signature:" prefix
        sig=$(echo "${output}" | awk '/^[1-9A-HJ-NP-Za-km-z]{60,}$/ {print; exit}')
    fi
    sig="${sig:-<unknown>}"

    echo ""
    echo "    ✓ Program ID: ${program_id}"
    echo "      Deploy tx:  ${sig}"
    echo "      Explorer:   https://explorer.solana.com/tx/${sig}?cluster=devnet"
    echo ""

    # Append entry template to devnet-deployments.md (user fills in any blanks).
    idl_hash="<missing>"
    if [[ -f "target/idl/${prog}.json" ]]; then
        idl_hash="sha256:$(shasum -a 256 "target/idl/${prog}.json" | awk '{print $1}')"
    fi
    {
        echo ""
        echo "## D${D_IDX}: ${prog} v0.1.0 — ${TODAY}"
        echo ""
        echo "- **Program ID:** \`${program_id}\`"
        echo "- **Deployer wallet:** \`$(solana address)\`"
        echo "- **Deploy tx:** \`${sig}\` ([explorer](https://explorer.solana.com/tx/${sig}?cluster=devnet))"
        echo "- **Source commit:** \`${GIT_SHA}\`"
        echo "- **Anchor version:** \`${ANCHOR_VER}\`"
        echo "- **Solana CLI version:** \`${SOLANA_VER}\`"
        echo "- **Anchor IDL hash:** \`${idl_hash}\`"
        echo "- **Smoke test:** pending"
        echo "- **Notes:** PoC deploy via ./scripts/devnet-deploy.sh. Built with anchor build --no-idl (proc-macro2 / source_file() workaround); IDL files extracted separately."
    } >> "${DEPLOYMENTS_MD}"

    D_IDX=$((D_IDX + 1))
done

echo "==> All four programs deployed."
echo ""
echo "    Appended D1-D4 templates to ${DEPLOYMENTS_MD}"
echo ""
echo "    Next: yarn ts-node scripts/devnet-init-pool.ts"
