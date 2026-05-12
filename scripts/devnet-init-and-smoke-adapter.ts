/**
 * Initialize the mock-yield-adapter (adapter_id = 1) on devnet, then run a
 * smoke round-trip to verify the Vault ↔ Adapter wiring.
 *
 * Phases:
 *   1. Read packages/frontend/lib/pool-config.json (created by
 *      devnet-init-pool.ts) for the Vault PDA + manager wallet.
 *   2. Derive AdapterState + adapter token vault PDAs under
 *      mock_yield_adapter program ID.
 *   3. If AdapterState doesn't exist, send adapter.initialize(adapter_id=1).
 *   4. Smoke (--smoke flag): wrap a small amount of SOL into the manager's
 *      wSOL ATA, deploy from Vault to adapter, simulate yield, return all
 *      to Vault. Print balances at each step.
 *   5. Update pool-config.json with the adapter program + PDAs so the
 *      frontend can target it.
 *
 * Idempotent — re-runs safely (init skipped if AdapterState exists).
 *
 * Run:
 *   cd packages/solana && yarn ts-node scripts/devnet-init-and-smoke-adapter.ts          # init only
 *   cd packages/solana && yarn ts-node scripts/devnet-init-and-smoke-adapter.ts --smoke  # init + smoke
 */

import {
  Connection,
  Keypair,
  PublicKey,
  SystemProgram,
  SYSVAR_RENT_PUBKEY,
  Transaction,
  TransactionInstruction,
  sendAndConfirmTransaction,
} from "@solana/web3.js";
import {
  TOKEN_PROGRAM_ID,
  ASSOCIATED_TOKEN_PROGRAM_ID,
  createAssociatedTokenAccountInstruction,
  createSyncNativeInstruction,
  getAssociatedTokenAddress,
  getAccount as getTokenAccount,
} from "@solana/spl-token";
import { createHash } from "crypto";
import { execSync as exec } from "child_process";
import { readFileSync, writeFileSync } from "fs";
import { homedir } from "os";
import { join } from "path";

// =============================================================================
// Configuration
// =============================================================================

const ADAPTER_ID = 1n;
const POOL_ID = 1n;
const RPC = "https://api.devnet.solana.com";
const ADAPTER_PROGRAM = new PublicKey("GphdojNR9tGC9e71VTBNTNXw8HLL4nqkhfeRrczuWuzb");
const WSOL_MINT = new PublicKey("So11111111111111111111111111111111111111112");

// PDA seeds — must match the Rust constants.
const ADAPTER_SEED = Buffer.from("adapter");
const ADAPTER_TOKEN_VAULT_SEED = Buffer.from("adapter-vault");
const VAULT_SEED = Buffer.from("vault");
const VAULT_USDC_SEED = Buffer.from("vault-usdc");

// =============================================================================
// Borsh primitives + helpers
// =============================================================================

function u64(n: bigint): Buffer {
  const b = Buffer.alloc(8);
  b.writeBigUInt64LE(n, 0);
  return b;
}

function discriminator(name: string): Buffer {
  return createHash("sha256").update(`global:${name}`).digest().subarray(0, 8);
}

function adapterIdBytes(): Buffer {
  return u64(ADAPTER_ID);
}

function poolIdBytes(): Buffer {
  return u64(POOL_ID);
}

// =============================================================================
// PDA derivation
// =============================================================================

function deriveAdapterState(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [ADAPTER_SEED, adapterIdBytes()],
    ADAPTER_PROGRAM
  );
}

function deriveAdapterTokenVault(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [ADAPTER_TOKEN_VAULT_SEED, adapterIdBytes()],
    ADAPTER_PROGRAM
  );
}

// =============================================================================
// Instruction builders
// =============================================================================

function ixInitializeAdapter(
  payer: PublicKey,
  manager: PublicKey,
  authorizedVault: PublicKey,
  tokenMint: PublicKey,
  adapterState: PublicKey,
  adapterTokenVault: PublicKey
): TransactionInstruction {
  const data = Buffer.concat([discriminator("initialize"), u64(ADAPTER_ID)]);
  return new TransactionInstruction({
    programId: ADAPTER_PROGRAM,
    keys: [
      { pubkey: payer, isSigner: true, isWritable: true },
      { pubkey: manager, isSigner: false, isWritable: false },
      { pubkey: authorizedVault, isSigner: false, isWritable: false },
      { pubkey: tokenMint, isSigner: false, isWritable: false },
      { pubkey: adapterState, isSigner: false, isWritable: true },
      { pubkey: adapterTokenVault, isSigner: false, isWritable: true },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
      { pubkey: SYSVAR_RENT_PUBKEY, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function ixDeployToAdapter(
  vaultProgram: PublicKey,
  manager: PublicKey,
  vault: PublicKey,
  usdcVault: PublicKey,
  adapterTokenVault: PublicKey,
  amount: bigint
): TransactionInstruction {
  const data = Buffer.concat([
    discriminator("deploy_to_adapter"),
    u64(POOL_ID),
    u64(amount),
  ]);
  return new TransactionInstruction({
    programId: vaultProgram,
    keys: [
      { pubkey: manager, isSigner: true, isWritable: false },
      { pubkey: vault, isSigner: false, isWritable: false },
      { pubkey: usdcVault, isSigner: false, isWritable: true },
      { pubkey: adapterTokenVault, isSigner: false, isWritable: true },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function ixSimulateYield(
  manager: PublicKey,
  adapterState: PublicKey,
  managerTokenAta: PublicKey,
  adapterTokenVault: PublicKey,
  amount: bigint
): TransactionInstruction {
  const data = Buffer.concat([
    discriminator("simulate_yield"),
    u64(ADAPTER_ID),
    u64(amount),
  ]);
  return new TransactionInstruction({
    programId: ADAPTER_PROGRAM,
    keys: [
      { pubkey: manager, isSigner: true, isWritable: false },
      { pubkey: adapterState, isSigner: false, isWritable: false },
      { pubkey: managerTokenAta, isSigner: false, isWritable: true },
      { pubkey: adapterTokenVault, isSigner: false, isWritable: true },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function ixReturnToVault(
  manager: PublicKey,
  adapterState: PublicKey,
  adapterTokenVault: PublicKey,
  vaultTokenAta: PublicKey,
  amount: bigint
): TransactionInstruction {
  const data = Buffer.concat([
    discriminator("return_to_vault"),
    u64(ADAPTER_ID),
    u64(amount),
  ]);
  return new TransactionInstruction({
    programId: ADAPTER_PROGRAM,
    keys: [
      { pubkey: manager, isSigner: true, isWritable: false },
      { pubkey: adapterState, isSigner: false, isWritable: false },
      { pubkey: adapterTokenVault, isSigner: false, isWritable: true },
      { pubkey: vaultTokenAta, isSigner: false, isWritable: true },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
    ],
    data,
  });
}

// =============================================================================
// Helpers
// =============================================================================

async function exists(conn: Connection, addr: PublicKey): Promise<boolean> {
  const info = await conn.getAccountInfo(addr);
  return info !== null;
}

async function tokenBalance(conn: Connection, ata: PublicKey): Promise<bigint> {
  try {
    const acc = await getTokenAccount(conn, ata);
    return acc.amount;
  } catch {
    return 0n;
  }
}

async function sendIx(
  conn: Connection,
  payer: Keypair,
  ixs: TransactionInstruction[],
  label: string
): Promise<string> {
  const tx = new Transaction().add(...ixs);
  console.log(`  → ${label}`);
  const sig = await sendAndConfirmTransaction(conn, tx, [payer], {
    commitment: "confirmed",
  });
  console.log(`    tx: ${sig}`);
  return sig;
}

function fmtSol(lamports: bigint): string {
  const whole = lamports / 1_000_000_000n;
  const frac = lamports % 1_000_000_000n;
  return `${whole}.${frac.toString().padStart(9, "0")} wSOL`;
}

function loadKeypair(): Keypair {
  // Honor `solana config get`'s keypair path so the active CLI wallet is
  // used — falls back to ~/.config/solana/id.json if the CLI isn't set up.
  let path = join(homedir(), ".config", "solana", "id.json");
  try {
    const out = exec("solana config get", { encoding: "utf8" });
    const match = out.match(/Keypair Path:\s*(\S+)/);
    if (match) path = match[1];
  } catch {
    // Fall through to default.
  }
  const data = JSON.parse(readFileSync(path, "utf8"));
  return Keypair.fromSecretKey(Uint8Array.from(data));
}

// =============================================================================
// Main
// =============================================================================

async function main() {
  const runSmoke = process.argv.includes("--smoke");
  const conn = new Connection(RPC, "confirmed");
  const payer = loadKeypair();

  const configPath = join(
    __dirname,
    "..",
    "..",
    "frontend",
    "lib",
    "pool-config.json"
  );
  const cfg = JSON.parse(readFileSync(configPath, "utf8"));
  const VAULT_PROGRAM = new PublicKey(cfg.programs.vault);
  const vaultPda = new PublicKey(cfg.pdas.vault);
  const usdcVaultPda = new PublicKey(cfg.pdas.usdcVault);
  const manager = new PublicKey(cfg.deployer);

  if (!payer.publicKey.equals(manager)) {
    console.warn(
      `⚠️  Active wallet ${payer.publicKey.toBase58()} ≠ recorded manager ${manager.toBase58()}.`
    );
    console.warn("    Smoke phase will fail (vault.deploy_to_adapter requires manager signature).");
  }

  console.log(`Adapter program:   ${ADAPTER_PROGRAM.toBase58()}`);
  console.log(`Vault PDA:         ${vaultPda.toBase58()}`);
  console.log(`Vault wSOL ATA:    ${usdcVaultPda.toBase58()}`);
  console.log(`Manager (payer):   ${payer.publicKey.toBase58()}`);
  console.log("");

  const [adapterStatePda] = deriveAdapterState();
  const [adapterTokenVaultPda] = deriveAdapterTokenVault();
  console.log(`AdapterState PDA:        ${adapterStatePda.toBase58()}`);
  console.log(`Adapter wSOL vault PDA:  ${adapterTokenVaultPda.toBase58()}`);
  console.log("");

  // ---- Phase 1: initialize (idempotent) ----
  if (await exists(conn, adapterStatePda)) {
    console.log("==> Adapter already initialized — skipping init.");
  } else {
    console.log("==> Initializing adapter…");
    await sendIx(
      conn,
      payer,
      [
        ixInitializeAdapter(
          payer.publicKey,
          manager,
          vaultPda,
          WSOL_MINT,
          adapterStatePda,
          adapterTokenVaultPda
        ),
      ],
      "adapter.initialize"
    );
  }

  // ---- Phase 2: write pool-config.json with adapter info ----
  const updatedCfg = {
    ...cfg,
    programs: { ...cfg.programs, mockYieldAdapter: ADAPTER_PROGRAM.toBase58() },
    pdas: {
      ...cfg.pdas,
      adapterState: adapterStatePda.toBase58(),
      adapterTokenVault: adapterTokenVaultPda.toBase58(),
    },
    adapterId: ADAPTER_ID.toString(),
  };
  writeFileSync(configPath, JSON.stringify(updatedCfg, null, 2) + "\n");
  console.log(`==> Updated ${configPath} with adapter info.`);

  if (!runSmoke) {
    console.log("\n✓ Init complete. Re-run with --smoke to exercise the round trip.");
    return;
  }

  // ---- Phase 3: smoke test ----
  console.log("\n==> Smoke test — Vault ↔ Adapter round trip");

  const vaultBalBefore = await tokenBalance(conn, usdcVaultPda);
  const adapterBalBefore = await tokenBalance(conn, adapterTokenVaultPda);
  console.log(`    Vault balance before:   ${fmtSol(vaultBalBefore)}`);
  console.log(`    Adapter balance before: ${fmtSol(adapterBalBefore)}`);

  const deployAmount = 50_000_000n; // 0.05 wSOL
  const yieldAmount = 5_000_000n;   // 0.005 wSOL

  if (vaultBalBefore < deployAmount) {
    console.error(
      `✗ Vault has insufficient balance (${fmtSol(vaultBalBefore)} < ${fmtSol(deployAmount)}). ` +
        `Deposit via the frontend first, then re-run.`
    );
    process.exit(1);
  }

  // Ensure manager has a wSOL ATA + enough wSOL for simulate_yield.
  const managerWsolAta = await getAssociatedTokenAddress(WSOL_MINT, payer.publicKey);
  const managerWsolExists = await exists(conn, managerWsolAta);
  const wrapIxs: TransactionInstruction[] = [];
  if (!managerWsolExists) {
    wrapIxs.push(
      createAssociatedTokenAccountInstruction(
        payer.publicKey,
        managerWsolAta,
        payer.publicKey,
        WSOL_MINT
      )
    );
  }
  const managerWsolBefore = managerWsolExists
    ? await tokenBalance(conn, managerWsolAta)
    : 0n;
  if (managerWsolBefore < yieldAmount) {
    const wrap = yieldAmount - managerWsolBefore;
    wrapIxs.push(
      SystemProgram.transfer({
        fromPubkey: payer.publicKey,
        toPubkey: managerWsolAta,
        lamports: Number(wrap),
      })
    );
    wrapIxs.push(createSyncNativeInstruction(managerWsolAta));
  }
  if (wrapIxs.length > 0) {
    await sendIx(conn, payer, wrapIxs, "wrap SOL → manager wSOL ATA");
  }

  // 1. Deploy from Vault to adapter.
  await sendIx(
    conn,
    payer,
    [
      ixDeployToAdapter(
        VAULT_PROGRAM,
        payer.publicKey,
        vaultPda,
        usdcVaultPda,
        adapterTokenVaultPda,
        deployAmount
      ),
    ],
    `vault.deploy_to_adapter(${fmtSol(deployAmount)})`
  );

  // 2. Simulate yield.
  await sendIx(
    conn,
    payer,
    [
      ixSimulateYield(
        payer.publicKey,
        adapterStatePda,
        managerWsolAta,
        adapterTokenVaultPda,
        yieldAmount
      ),
    ],
    `adapter.simulate_yield(${fmtSol(yieldAmount)})`
  );

  // 3. Return everything to vault.
  const adapterBalAfterYield = await tokenBalance(conn, adapterTokenVaultPda);
  await sendIx(
    conn,
    payer,
    [
      ixReturnToVault(
        payer.publicKey,
        adapterStatePda,
        adapterTokenVaultPda,
        usdcVaultPda,
        adapterBalAfterYield
      ),
    ],
    `adapter.return_to_vault(${fmtSol(adapterBalAfterYield)})`
  );

  // ---- Assertions ----
  const vaultBalAfter = await tokenBalance(conn, usdcVaultPda);
  const adapterBalAfter = await tokenBalance(conn, adapterTokenVaultPda);
  console.log(`\n    Vault balance after:    ${fmtSol(vaultBalAfter)}`);
  console.log(`    Adapter balance after:  ${fmtSol(adapterBalAfter)}`);

  const expectedVaultDelta = yieldAmount; // -deploy + (deploy + yield) = +yield
  const actualVaultDelta = vaultBalAfter - vaultBalBefore;
  if (actualVaultDelta !== expectedVaultDelta) {
    console.error(
      `✗ Vault delta mismatch: expected +${fmtSol(expectedVaultDelta)}, got ${
        actualVaultDelta >= 0n ? "+" : ""
      }${fmtSol(actualVaultDelta)}`
    );
    process.exit(1);
  }
  if (adapterBalAfter !== 0n) {
    console.error(`✗ Adapter not empty: ${fmtSol(adapterBalAfter)}`);
    process.exit(1);
  }

  console.log("\n✓ Round trip succeeded.");
  console.log(`  Vault gained ${fmtSol(yieldAmount)} of "yield" via the adapter.`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
