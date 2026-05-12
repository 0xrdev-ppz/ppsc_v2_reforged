#!/usr/bin/env bash
#
# Run `anchor build` inside the Dockerfile.build container, materializing
# .so / IDL / TS-type artifacts on the host via a bind mount.
#
# Prerequisites:
#   - Docker Desktop (or any Docker daemon) running on the host.
#   - This script lives at packages/solana/scripts/docker-build.sh and is
#     run from the packages/solana/ directory:
#       cd packages/solana
#       ./scripts/docker-build.sh
#
# After a successful run, host-side artifacts are at:
#   packages/solana/target/deploy/{mandate,shares,position_nft,vault}.so
#   packages/solana/target/idl/*.json
#   packages/solana/target/types/*.ts
#
# Host `cargo test --all` continues to work natively against Rust 1.85.0
# (no Docker needed); only the BPF compile path goes through the container.
#
# See documents/known-issues.md §1 for why this script exists.

set -euo pipefail

IMAGE_TAG="pp-solana-build:0.30.1"

# Move to the packages/solana/ directory regardless of where the script
# was invoked from, so the bind mount and build context are deterministic.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SOLANA_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${SOLANA_DIR}"

echo "==> Building Docker image ${IMAGE_TAG} (first run only; cached after)"
docker build -t "${IMAGE_TAG}" -f Dockerfile.build .

echo "==> Running 'anchor build' inside container"
echo "    bind mount: ${SOLANA_DIR} -> /work"
docker run \
  --rm \
  --user "$(id -u):$(id -g)" \
  -v "${SOLANA_DIR}:/work" \
  -w /work \
  "${IMAGE_TAG}" \
  anchor build

echo ""
echo "==> Build complete. Artifacts:"
ls -lh target/deploy/*.so 2>/dev/null || echo "    (no .so files found — check container logs above)"

echo ""
echo "==> Next steps:"
echo "    1. anchor keys sync       # regenerate program keypairs + declare_id"
echo "    2. ./scripts/docker-build.sh   # rebuild with new IDs"
echo "    3. ./scripts/devnet-deploy.sh  # ship to devnet"
echo ""
echo "    See documents/devnet-poc.md for the full runbook."
