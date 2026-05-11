# Pool Party v2 — Solana Workspace

The Solana hub. All custody, share accounting, NAV, and per-pool Mandate live here. EVM satellites are deployed in Phase 2.

> **Status:** Phase 1 in progress. Mandate (step 1) and Shares Manager (step 2) landed. Position NFT (step 3) next — pending architectural decision (see plan §7.1).

---

## Programs

| Program | Path | Phase | Status |
|---|---|---|---|
| `mandate` | `programs/mandate/` | 1 | ✓ implemented + tested |
| `shares` | `programs/shares/` | 1 | ✓ implemented + tested |
| `position-nft` | _(pending)_ | 1 | next |
| `vault` | _(pending)_ | 1 | blocked on position-nft |
| `manager` | _(pending)_ | 1 | blocked on vault |
| `router` | _(pending)_ | 1 | blocked on manager |
| `registry` | _(pending)_ | 1 | parallel to vault |
| `factory` | _(pending)_ | 1 | parallel to vault |
| `oracle` | _(pending)_ | 1 | parallel to vault |
| `marginfi-adapter` | _(pending)_ | 1 | last in Phase 1 |

See [`../../documents/plans/solana-master-vault-phases.md`](../../documents/plans/solana-master-vault-phases.md) §3 for the full sequence.

---

## Prerequisites

| Tool | Version | How to install |
|---|---|---|
| Solana CLI / Agave | `2.3+` (platform-tools must ship Rust ≥ 1.85 for edition2024) | `sh -c "$(curl -sSfL https://release.anza.xyz/stable/install)"` |
| Rust | `1.85.0` (pinned in `rust-toolchain.toml`; floor for edition2024) | `rustup install 1.85.0` |
| Anchor | `0.30.1` (pinned in `Anchor.toml` — see note below) | `cargo install --git https://github.com/coral-xyz/anchor anchor-cli --tag v0.30.1` |
| Node | `20+` | `nvm install 20` |
| Yarn | `1.x` | `npm i -g yarn` |

**Why Anchor 0.30, not 0.31:** Anchor 0.31 pulls transitive Solana 2.x crypto crates (`crypto-common 0.2.x` etc.) that require Rust's `edition = "2024"`, stabilized in Rust 1.85. The cargo bundled inside Solana / Agave platform-tools — which `anchor build` actually invokes for SBF compilation — is still on 1.84 as of Agave 2.3. Anchor 0.30 stays on Solana 1.x deps and builds cleanly against current platform-tools. We re-evaluate when Anza ships platform-tools with Rust ≥ 1.85.

Optional but recommended:

- `cargo install solana-verify` — reproducible-build verification before mainnet
- `clippy` (auto-installed with the pinned toolchain)
- `sec3-cli` — Solana-specific static analysis

---

## Quick start

```bash
cd packages/solana

# 1. Install TS deps for integration tests
yarn install

# 2. Build all programs (writes IDLs + .so artifacts to target/)
anchor build

# 3. Run pure-Rust unit tests for one program (fast — milliseconds)
cargo test -p mandate
cargo test -p shares

# 4. Run all Anchor integration tests against a local validator
anchor test
```

`anchor test` spins up a `solana-test-validator` with the cloned accounts listed in `Anchor.toml` and runs the TS suite under `tests/`.

---

## Test layout

| Layer | Tooling | Where | When to run |
|---|---|---|---|
| Pure-Rust math / validators | `cargo test -p <crate>` | inline `#[cfg(test)] mod tests` in each `src/*.rs` | every save during dev |
| Anchor program-internal | `cargo test -p <crate>` | same — Anchor's `Result<T>` works in unit tests | every change to a handler |
| Anchor integration (full ix flow) | `anchor test` | `tests/<program>.ts` | before push |
| Property / fuzz | `proptest`, Loro | `tests/property/<program>.rs` | pre-audit |
| Cross-runtime parity | golden-vector consumer | `tests/cross-runtime/` (Phase 4) | pre-audit |

The TDD policy in [`../../CLAUDE.md`](../../CLAUDE.md) §10 is binding here. Every state-changing handler must have: happy path, each access-control branch, each input boundary, each error variant, idempotency case, and ≥1 adversarial test (see the `pp-security-review` skill catalogue).

Coverage targets (from [`../../documents/smart-contracts.md`](../../documents/smart-contracts.md) §11.1):

- Mandate, Vault, CCTP V2 Adapter, Withdrawal Protection: **100%** unit + required integration + required fuzz + **required formal verification** before mainnet.
- Shares Manager, Position NFT, Liquidity Manager, Oracle, Insurance, Guardian: **100%** unit + required integration + required fuzz; FV recommended.
- Each Adapter: **≥ 95%** unit + required integration.

---

## Local validator workflow

```bash
# Terminal 1: start a fresh validator
solana-test-validator --reset

# Terminal 2: point CLI at it
solana config set --url localhost

# Build + deploy everything
anchor build
anchor deploy

# Verify the on-chain program IDs match Anchor.toml
anchor keys list
```

If the keys differ from `Anchor.toml`, run `anchor keys sync` and rebuild.

---

## Devnet deployment (Phase 1.25 milestone)

> Full procedure documented in [`../../documents/plans/solana-master-vault-phases.md`](../../documents/plans/solana-master-vault-phases.md) Phase 1.25. Quick reference below.

```bash
# 1. Switch CLI to devnet
solana config set --url https://api.devnet.solana.com
solana airdrop 5                       # rate-limited; may need multiple attempts

# 2. Build with the devnet program IDs declared in Anchor.toml
anchor build

# 3. Deploy
anchor deploy --provider.cluster devnet

# 4. Initialize state via your TS deployment script (forthcoming)
yarn ts-node scripts/devnet-init-pool.ts
```

After each successful devnet deploy, append the deployed program ID + transaction signature to `documents/plans/devnet-deployments.md` (will be created when the first program lands on devnet) so the team can replay/inspect history.

**Devnet is not mainnet.** Devnet RPC is rate-limited and validators are unstable — never benchmark gas or finality there. For load testing, use a private validator network.

---

## Constraints summary (read [`../../CLAUDE.md`](../../CLAUDE.md) for the authoritative list)

### Hard rules every program here must satisfy

- Anchor pinned to `0.31.1`; Rust pinned to `1.79.0` via `rust-toolchain.toml`.
- All accounts use `Account<'info, T>` (discriminator + owner check) — never raw `AccountInfo` for typed data.
- All authorities use `Signer<'info>` — never accept a raw `AccountInfo` for an authority.
- All PDAs use canonical bumps pinned in the constraint (`bump = state.bump`).
- `init` (one-shot) only; `init_if_needed` is **forbidden** unless re-init is explicitly safe and documented.
- All arithmetic uses `checked_*` ; no truncating `as` casts without a bounds proof.
- After every state-mutating CPI, the caller must `account.reload()` before reading.
- Bounded SPL approvals only (per-operation); revoke after the call.
- `clippy -- -D warnings` clean before merge.

### Pre-merge checklist

1. `cargo test -p <changed crate>` green.
2. `anchor test` green.
3. `clippy -- -D warnings` clean.
4. Coverage on changed files meets the layer target.
5. At least one adversarial test added (run through `pp-security-review` skill checklist).
6. Pre-commit secret scan per `../../CLAUDE.md` §9.

---

## Troubleshooting

| Symptom | Cause / fix |
|---|---|
| `error: linker 'cc' not found` | macOS: `xcode-select --install`. Linux: install build-essential. |
| `Unable to read keypair file` | `solana-keygen new --no-bip39-passphrase -o ~/.config/solana/id.json` (this is a **dev** key — never use it for mainnet). |
| `error[E0463]: can't find crate for 'std'` | Anchor build trying to compile for SBF without the right toolchain. Run `anchor build` from inside `packages/solana/`, not the repo root. |
| `feature 'edition2024' is required ... not stabilized in this version of Cargo (1.84.x)` on `anchor build` | **Active ecosystem-level blocker.** Anza's platform-tools cargo is pinned to 1.84 across every released version; RustCrypto chain (`crypto-common 0.2`, `digest 0.11`, `hybrid-array 0.4`) requires edition2024 (Rust 1.85+). Workaround: continue development against host-target `cargo test`, which uses Rust 1.85.0 and passes 58/58 unit tests. See [`../../documents/known-issues.md`](../../documents/known-issues.md#1-anchor-build-fails-on-crypto-common-021--edition2024-phase-1-deferred) for the full root-cause analysis and what unblocks it. |
| `Anchor.toml programs.<cluster>.<name>` mismatch | `anchor keys sync` then `anchor build`. |
| `anchor test` hangs forever | Old test-validator state. `rm -rf test-ledger/ .anchor/` then retry. |
| TS test imports red in IDE | Run `anchor build` first — types are generated under `target/types/`. |
| `cargo test` fails with "no test exists" | Probably you ran from the repo root; `cd packages/solana` first. |

---

## What this workspace deliberately does NOT include

- **Foundry / Solidity code.** That goes under `../evm/` in Phase 2.
- **Cross-runtime golden vectors.** Those land in `../shared/` in Phase 4.
- **Deployment scripts for mainnet.** Those are intentionally human-only — see `CLAUDE.md` §8.
- **Backend keys, RPC URLs, or any secret material.** Use `.env` (gitignored) at the repo root.

---

## References

- Architecture: [`../../documents/smart-contracts.md`](../../documents/smart-contracts.md)
- Plan: [`../../documents/plans/solana-master-vault-phases.md`](../../documents/plans/solana-master-vault-phases.md)
- Security: [`../../documents/recommendations.md`](../../documents/recommendations.md)
- Operating directives: [`../../CLAUDE.md`](../../CLAUDE.md)
- Anchor docs: https://www.anchor-lang.com/
- Solana docs: https://docs.solana.com/
- Solana 2026 security checklist: https://www.zealynx.io/blogs/solana-security-checklist
