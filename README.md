# Pool Party v2 — Solana Programs

An Anchor workspace for the Pool Party v2 vault stack on Solana. Each pool is a self-contained set of accounts: an immutable rulebook (Mandate), a USDC custody program (Vault), pure-math share accounting (Shares Manager), an investor-facing position NFT (Position NFT), and one or more yield adapters that the manager can delegate idle USDC into.

---

## What this workspace does

**Per-pool, on-chain primitives:**

- **USDC custody with PDA ownership.** The Vault holds a pool's idle USDC in a PDA-owned SPL token account. No human keypair can move funds — only the Vault PDA can sign transfers out, and only along the paths encoded in its instructions.
- **Bounded manager delegation.** A pool's manager never receives unbounded approval. The Vault grants per-operation SPL delegate approvals (never `u64::MAX`) and revokes after each call. The manager can deploy idle USDC into a whitelisted adapter to open or top up a position, but cannot drain the vault.
- **Mandate-enforced adapter whitelist.** Each pool's Mandate is `init`-once-and-frozen. It declares `allowed_adapters`, exposure caps (`max_single_exposure_bps`, `max_allocation_per_token_bps`, `max_drawdown_bps`), the minimum idle ratio the manager must keep liquid, leverage policy, and (for protected withdrawals) the threshold + grace period. The Mandate is the source of truth — the Vault, Shares Manager, and Position NFT all read from it.
- **24h rolling withdrawal rate-limit.** A per-pool sliding window caps how much USDC can leave the Vault in any 24-hour stretch as a basis-point fraction of TVL. Exceeding the cap doesn't revert the withdrawal — it queues it.
- **1h per-user velocity cap.** Independent of the global rate-limit, each investor's outflow is metered against their own balance over a 1-hour window. Prevents a single whale from monopolizing the global budget.
- **FIFO withdrawal queue.** Withdrawals that exceed either limit are written to a bounded on-chain queue and processed in order as the rate-limit window rolls. No off-chain coordination required.
- **Share-based accounting.** The Shares Manager owns one `SharesState` PDA per pool and is the sole authority on mint/burn math. The Vault PDA, pinned at init, is the only program allowed to mutate it. Every bps and rounding invariant is covered by pure-Rust unit tests before the handler is allowed near state.
- **Position NFT that survives vault compromise.** Each investor's position is a Metaplex Core asset (wallet-visible) plus a `PositionData` PDA owned by the Position NFT program — not the Vault. The position remains valid proof of balance even if the Vault program were exploited.

---

## Programs

| Program | Path | Role |
|---|---|---|
| `mandate` | `programs/mandate/` | Per-pool immutable rulebook (allowed adapters, exposure caps, leverage policy, withdrawal protection thresholds). Pure validator — other programs deserialize and call its impl methods directly, no CPI overhead. |
| `shares` | `programs/shares/` | Pure-math share accounting. Mint/burn/preview-deposit/preview-withdraw. Vault PDA is the sole mutator. |
| `position-nft` | `programs/position-nft/` | Metaplex Core asset + `PositionData` PDA per investor. Source of truth for individual balances. |
| `vault` | `programs/vault/` | USDC custody, manager delegation, withdrawal rate-limit, per-user velocity cap, FIFO queue, `deploy_to_adapter`. |
| `mock-yield-adapter` | `programs/mock-yield-adapter/` | PoC adapter (passive token hold + manual yield injection) used to exercise the Vault → adapter → Vault round-trip end-to-end. |

---

## Yield adapters

Adapters are the only thing a manager can move pool funds into. Each adapter is a separate on-chain program with a uniform shape:

1. `Vault.deploy_to_adapter` — Vault PDA signs an SPL transfer into the adapter's PDA-owned token account.
2. Adapter-specific CPI — opens / tops up the underlying position (LP, lending, etc.).
3. `Adapter.return_to_vault` — adapter PDA signs the transfer back to the Vault's token account.

Per workspace policy, **production adapters must be stateless**: tokens transit through, they never rest on the adapter. The `mock-yield-adapter` shipped here is a pragmatic PoC stand-in (it does hold tokens) so we can exercise the manager-delegation flow without depending on a third-party protocol on devnet.

**Planned production adapters (same shape, real strategy CPI):**

- **Orca** — concentrated-liquidity Whirlpool positions. The adapter opens, adjusts, and closes a tick-range position on behalf of the pool; the Vault never touches Whirlpool accounts directly.
- **Raydium** — CLMM and standard AMM positions. Same pattern as Orca: the adapter is the only thing that knows Raydium's account layout; the Vault sees a uniform `deploy` / `return` interface.

A pool's Mandate decides which adapters are reachable. A manager whose Mandate doesn't list Orca cannot deploy to Orca, even if the Orca adapter is otherwise functional on-chain.

---

## Manager delegation flow

```
                            ┌──────────────┐
                            │   Mandate    │  (immutable allowlist)
                            └──────┬───────┘
                                   │ read
                                   ▼
   ┌─────────┐   approve_manager   ┌──────────┐   deploy_to_adapter   ┌────────────┐
   │ Manager │ ──────────────────► │  Vault   │ ────────────────────► │  Adapter   │
   │ keypair │ ◄────────────────── │ PDA      │ ◄──────────────────── │ (Orca /    │
   └─────────┘   revoke_approval   └──────────┘   return_to_vault     │  Raydium / │
                                                                       │  mock)     │
                                                                       └────────────┘
```

- `approve_manager(amount)` grants a bounded SPL delegate approval — the manager can spend up to `amount`, and only into a Mandate-whitelisted adapter.
- `deploy_to_adapter(amount)` is the only instruction that actually moves funds out, and it re-checks the Mandate before transferring.
- `revoke_approval` zeroes the delegate so a stale approval can't be reused later.
- Investor withdrawals go through `withdraw_to` (immediate, if under both rate-limit and velocity caps) or land in the FIFO queue and are drained by `process_queue` as the 24h window rolls.

---

## Prerequisites

| Tool | Version | How to install |
|---|---|---|
| Solana CLI / Agave | `2.3+` | `sh -c "$(curl -sSfL https://release.anza.xyz/stable/install)"` |
| Rust | `1.85.0` (pinned in `rust-toolchain.toml`; floor for edition2024) | `rustup install 1.85.0` |
| Anchor | `0.30.1` (pinned in `Anchor.toml` — see note below) | `cargo install --git https://github.com/coral-xyz/anchor anchor-cli --tag v0.30.1` |
| Node | `20+` | `nvm install 20` |
| Yarn | `1.x` | `npm i -g yarn` |

**Why Anchor 0.30, not 0.31:** Anchor 0.31 pulls transitive Solana 2.x crypto crates (`crypto-common 0.2.x` etc.) that require Rust's `edition = "2024"`, stabilized in Rust 1.85. The cargo bundled inside Solana / Agave platform-tools — which `anchor build` actually invokes for SBF compilation — is still on 1.84 as of Agave 2.3. Anchor 0.30 stays on Solana 1.x deps and builds cleanly against current platform-tools. Re-evaluate when Anza ships platform-tools with Rust ≥ 1.85.

Optional but recommended:

- `cargo install solana-verify` — reproducible-build verification before mainnet
- `clippy` (auto-installed with the pinned toolchain)
- `sec3-cli` — Solana-specific static analysis

---

## Quick start

```bash
# 1. Install TS deps for integration tests + scripts
yarn install

# 2. Build all programs. The `--no-idl` flag is REQUIRED — see Troubleshooting.
anchor build --no-idl

# 3. Pure-Rust unit tests on the host (milliseconds)
cargo test -p mandate
cargo test -p shares
cargo test -p position-nft
cargo test -p vault
cargo test -p mock-yield-adapter

# 4. Extract IDL files (anchor build --no-idl skipped them)
yarn ts-node scripts/extract-idls.ts

# 5. Run all Anchor integration tests against a local validator
anchor test --skip-build   # --skip-build because `anchor test` otherwise runs `build` without --no-idl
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

Every state-mutating handler is expected to ship with: happy path, each access-control branch, each input boundary, each error variant, an idempotency case, and at least one adversarial test.

---

## Local validator workflow

```bash
# Terminal 1: fresh validator
solana-test-validator --reset

# Terminal 2: point CLI at it
solana config set --url localhost

# Build + deploy everything
anchor build
anchor deploy

# Verify on-chain program IDs match Anchor.toml
anchor keys list
```

If the keys differ from `Anchor.toml`, run `anchor keys sync` and rebuild.

---

## Devnet deployment

```bash
# 1. Switch CLI to devnet
solana config set --url https://api.devnet.solana.com
solana airdrop 5                       # rate-limited; may need multiple attempts

# 2. Build with the devnet program IDs declared in Anchor.toml
anchor build

# 3. Deploy
anchor deploy --provider.cluster devnet

# 4. Initialize a pool end-to-end (Mandate → Vault → Shares → Position NFT)
yarn ts-node scripts/devnet-init-pool.ts

# 5. Smoke-test the adapter round-trip (deposit → deploy → simulate yield → return)
yarn ts-node scripts/devnet-init-and-smoke-adapter.ts
```

**Devnet is not mainnet.** Devnet RPC is rate-limited and validators are unstable — never benchmark finality or fees there.

---

## Hard rules every program must satisfy

- All accounts use `Account<'info, T>` (discriminator + owner check) — never raw `AccountInfo` for typed data.
- All authorities use `Signer<'info>` — never accept a raw `AccountInfo` for an authority.
- All PDAs use canonical bumps pinned in the constraint (`bump = state.bump`).
- `init` (one-shot) only; `init_if_needed` is **forbidden** unless re-init is explicitly safe and documented.
- All arithmetic uses `checked_*`; no truncating `as` casts without a bounds proof.
- After every state-mutating CPI, the caller `account.reload()`s before reading.
- Bounded SPL approvals only (per-operation); revoke after the call.
- `clippy -- -D warnings` clean before merge.

---

## Troubleshooting

| Symptom | Cause / fix |
|---|---|
| `error: linker 'cc' not found` | macOS: `xcode-select --install`. Linux: install build-essential. |
| `Unable to read keypair file` | `solana-keygen new --no-bip39-passphrase -o ~/.config/solana/id.json` (dev key — never use for mainnet). |
| `error[E0463]: can't find crate for 'std'` | Anchor build is targeting SBF without the right toolchain. Run `anchor build` from inside this workspace, not a parent directory. |
| `feature 'edition2024' is required ... not stabilized in this version of Cargo (1.84.x)` | Anza platform-tools cargo can't parse `edition = "2024"` declared by newer transitive deps. Dep pins in `Cargo.toml` and `programs/vault/Cargo.toml` force the resolver to pre-edition2024 versions of the RustCrypto chain + utility crates. |
| `error[E0599]: no method named 'source_file' found for struct 'proc_macro2::Span'` during `anchor build` | anchor-syn 0.30.1's IDL pass calls an API that platform-tools rustc doesn't have. Use `anchor build --no-idl` to skip IDL generation. Frontend IDLs are produced separately by `scripts/extract-idls.ts`. |
| `Error: Function ... Stack offset of NNNN exceeded max offset of 4096 bytes` | The SBF VM caps every function's stack at 4 KB. Vault's handlers were restructured: `Box<Account<'info, T>>` on large account refs, `WINDOW_CAPACITY: 256 → 64`, `QUEUE_CAPACITY: 64 → 16`, and `initialize` split into three instructions (`initialize` + `initialize_window` + `initialize_queue`). |
| `Anchor.toml programs.<cluster>.<name>` mismatch | `anchor keys sync` then `anchor build`. |
| `anchor test` hangs forever | Old test-validator state. `rm -rf test-ledger/ .anchor/` then retry. |
| TS test imports red in IDE | Run `anchor build` first — types are generated under `target/types/`. |

---

## References

- Anchor docs: https://www.anchor-lang.com/
- Solana docs: https://docs.solana.com/
- Metaplex Core: https://developers.metaplex.com/core
- Orca Whirlpools: https://docs.orca.so/
- Raydium CLMM: https://docs.raydium.io/
