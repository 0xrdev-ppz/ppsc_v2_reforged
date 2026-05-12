/**
 * Initialize pool_id = 1 on Solana devnet.
 *
 * Calls the five-instruction init sequence:
 *   1. mandate.initialize(pool_id, args)
 *   2. shares.initialize(pool_id, vault_pda)
 *   3. vault.initialize(pool_id, is_hub, manager, mandate_pda, shares_state_pda)
 *   4. vault.initialize_window(pool_id)
 *   5. vault.initialize_queue(pool_id)
 *
 * Why raw @solana/web3.js instead of Anchor's typed client:
 *   We built with `anchor build --no-idl` (documents/known-issues.md §2),
 *   so there are no `target/idl/*.json` files to feed Anchor's Program
 *   class. Hand-encoding the instructions via discriminator + borsh
 *   sidesteps the IDL dependency for this PoC. The frontend will get
 *   hand-crafted IDLs (scripts/extract-idls.ts) once it needs them.
 *
 * Output:
 *   - On-chain: five new account PDAs initialized.
 *   - Local: packages/frontend/lib/pool-config.json with all addresses
 *     for the frontend to consume (gitignored).
 *
 * Run:
 *   cd packages/solana && yarn ts-node scripts/devnet-init-pool.ts
 *
 * Prerequisites:
 *   - `solana config set --url https://api.devnet.solana.com`
 *   - Deployer wallet has ≥ 0.5 SOL (rent for 5 PDAs).
 *   - All four programs deployed (D1-D4 in devnet-deployments.md).
 */

import {
  Connection,
  Keypair,
  PublicKey,
  SystemProgram,
  Transaction,
  TransactionInstruction,
  sendAndConfirmTransaction,
} from "@solana/web3.js";
import { TOKEN_PROGRAM_ID } from "@solana/spl-token";
import { createHash } from "crypto";
import { readFileSync, writeFileSync, mkdirSync } from "fs";
import { homedir } from "os";
import { join, dirname } from "path";

// =============================================================================
// Configuration — pool_id = 1, base_asset = wSOL
// =============================================================================

const POOL_ID = 1n;
const IS_HUB = true;
const RPC = "https://api.devnet.solana.com";

const WSOL_MINT = new PublicKey("So11111111111111111111111111111111111111112");

// Program IDs from D1-D4 (see documents/plans/devnet-deployments.md).
const MANDATE_PROGRAM = new PublicKey(
  "C3Ump8dHQViSL6fPajFK7ARXF9MYTx7mAfsTFc2B98uN"
);
const SHARES_PROGRAM = new PublicKey(
  "8HX6hAGcaYZbqTFDXRjQtpA1abkVigsZ4EF75v8WEJGV"
);
const POSITION_NFT_PROGRAM = new PublicKey(
  "EaYTFQfiyFcGYVCPthfyhHUYZrvUAncmKPyTdYYew2Xu"
);
const VAULT_PROGRAM = new PublicKey(
  "7gg9rFKhmbSirtwZqz8LtYvfMiZdMHsW7cnttPzhRRrc"
);

// PDA seeds (must match the Rust constants).
const MANDATE_SEED = Buffer.from("mandate");
const SHARES_SEED = Buffer.from("shares");
const VAULT_SEED = Buffer.from("vault");
const VAULT_USDC_SEED = Buffer.from("vault-usdc");
const VAULT_WINDOW_SEED = Buffer.from("vault-window");
const VAULT_QUEUE_SEED = Buffer.from("vault-queue");

// =============================================================================
// Borsh primitive encoders.
// Buffer layout: little-endian for integers, fixed-size for Pubkey, length-
// prefixed (u32 LE) for Vec<T>, single tag byte for bool.
// =============================================================================

function u8(n: number): Buffer {
  const b = Buffer.alloc(1);
  b.writeUInt8(n, 0);
  return b;
}

function bool(v: boolean): Buffer {
  return u8(v ? 1 : 0);
}

function u16(n: number): Buffer {
  const b = Buffer.alloc(2);
  b.writeUInt16LE(n, 0);
  return b;
}

function u32(n: number): Buffer {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n, 0);
  return b;
}

function u64(n: bigint): Buffer {
  const b = Buffer.alloc(8);
  b.writeBigUInt64LE(n, 0);
  return b;
}

function i64(n: bigint): Buffer {
  const b = Buffer.alloc(8);
  b.writeBigInt64LE(n, 0);
  return b;
}

function pubkey(pk: PublicKey): Buffer {
  return Buffer.from(pk.toBytes());
}

function vec<T>(items: T[], encoder: (t: T) => Buffer): Buffer {
  return Buffer.concat([u32(items.length), ...items.map(encoder)]);
}

function discriminator(name: string): Buffer {
  // Anchor 0.30 instruction discriminator: first 8 bytes of
  // sha256("global:<ix_name>").
  return createHash("sha256").update(`global:${name}`).digest().subarray(0, 8);
}

// =============================================================================
// PDA derivation
// =============================================================================

function poolIdLeBytes(): Buffer {
  return u64(POOL_ID);
}

function deriveMandate(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [MANDATE_SEED, poolIdLeBytes()],
    MANDATE_PROGRAM
  );
}
function deriveSharesState(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [SHARES_SEED, poolIdLeBytes()],
    SHARES_PROGRAM
  );
}
function deriveVault(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [VAULT_SEED, poolIdLeBytes()],
    VAULT_PROGRAM
  );
}
function deriveUsdcVault(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [VAULT_USDC_SEED, poolIdLeBytes()],
    VAULT_PROGRAM
  );
}
function deriveVaultWindow(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [VAULT_WINDOW_SEED, poolIdLeBytes()],
    VAULT_PROGRAM
  );
}
function deriveVaultQueue(): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [VAULT_QUEUE_SEED, poolIdLeBytes()],
    VAULT_PROGRAM
  );
}

// =============================================================================
// Instruction builders
// =============================================================================

// Placeholder adapter for the deposit-only PoC. The mandate validator
// requires allowed_adapters to be non-empty (mandate/src/state.rs:321),
// but we don't actually call any adapter from the vault yet. Using
// SystemProgram as a sentinel — any operation against this "adapter"
// would no-op since the vault doesn't dispatch to it.
const PLACEHOLDER_ADAPTER = SystemProgram.programId;

function buildMandateInitArgs(): Buffer {
  // MandateInitArgs struct field order (must match programs/mandate/src/state.rs).
  return Buffer.concat([
    // allowed_adapters: Vec<Pubkey> — placeholder; deposit-only PoC doesn't dispatch.
    vec<PublicKey>([PLACEHOLDER_ADAPTER], pubkey),
    // allowed_tokens: Vec<Pubkey> — wSOL only
    vec<PublicKey>([WSOL_MINT], pubkey),
    u16(10000), // max_single_exposure_bps
    u16(10000), // max_allocation_per_token_bps
    u16(5000),  // max_drawdown_bps
    u16(10000), // min_idle_ratio_bps (100% idle for deposit-only PoC)
    bool(false), // allow_leverage
    u32(10000), // max_leverage_ratio_bps (1x = no leverage; required if allow_leverage=false)
    u16(500),   // manager_min_stake_bps
    u16(5000),  // massive_withdraw_threshold_bps
    i64(86400n), // grace_period_seconds (24h)
    u16(10),    // max_concurrent_positions
    u16(0),     // cross_chain_allocation_bps
    vec<number>([], (n) => u32(n)),         // allowed_satellite_chains
    vec<PublicKey>([], pubkey),              // allowed_bridges
    vec<{ adapter: PublicKey; level: number }>(
      [],
      (e) => Buffer.concat([pubkey(e.adapter), u8(e.level)])
    ), // execution_levels
    u16(2000), // withdrawal_rate_limit_bps
    pubkey(SystemProgram.programId), // oracle_config (placeholder)
  ]);
}

function ixMandateInitialize(
  payer: PublicKey,
  authority: PublicKey,
  mandatePda: PublicKey
): TransactionInstruction {
  const data = Buffer.concat([
    discriminator("initialize"),
    u64(POOL_ID),
    buildMandateInitArgs(),
  ]);
  return new TransactionInstruction({
    programId: MANDATE_PROGRAM,
    keys: [
      { pubkey: payer, isSigner: true, isWritable: true },
      { pubkey: authority, isSigner: false, isWritable: false },
      { pubkey: mandatePda, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function ixSharesInitialize(
  payer: PublicKey,
  sharesStatePda: PublicKey,
  vaultPda: PublicKey
): TransactionInstruction {
  const data = Buffer.concat([
    discriminator("initialize"),
    u64(POOL_ID),
    pubkey(vaultPda),
  ]);
  return new TransactionInstruction({
    programId: SHARES_PROGRAM,
    keys: [
      { pubkey: payer, isSigner: true, isWritable: true },
      { pubkey: sharesStatePda, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function ixVaultInitialize(
  payer: PublicKey,
  vaultPda: PublicKey,
  usdcVaultPda: PublicKey,
  manager: PublicKey,
  mandatePda: PublicKey,
  sharesStatePda: PublicKey
): TransactionInstruction {
  // InitializeVault Accounts struct order: payer, base_asset, vault, usdc_vault,
  // token_program, system_program.
  // Function args: pool_id, is_hub, manager, mandate, shares_state.
  const data = Buffer.concat([
    discriminator("initialize"),
    u64(POOL_ID),
    bool(IS_HUB),
    pubkey(manager),
    pubkey(mandatePda),
    pubkey(sharesStatePda),
  ]);
  return new TransactionInstruction({
    programId: VAULT_PROGRAM,
    keys: [
      { pubkey: payer, isSigner: true, isWritable: true },
      { pubkey: WSOL_MINT, isSigner: false, isWritable: false },
      { pubkey: vaultPda, isSigner: false, isWritable: true },
      { pubkey: usdcVaultPda, isSigner: false, isWritable: true },
      { pubkey: TOKEN_PROGRAM_ID, isSigner: false, isWritable: false },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function ixVaultInitializeWindow(
  payer: PublicKey,
  vaultPda: PublicKey,
  windowPda: PublicKey
): TransactionInstruction {
  // InitializeWindow Accounts order: payer, vault (read), window (init), system_program.
  const data = Buffer.concat([
    discriminator("initialize_window"),
    u64(POOL_ID),
  ]);
  return new TransactionInstruction({
    programId: VAULT_PROGRAM,
    keys: [
      { pubkey: payer, isSigner: true, isWritable: true },
      { pubkey: vaultPda, isSigner: false, isWritable: false },
      { pubkey: windowPda, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data,
  });
}

function ixVaultInitializeQueue(
  payer: PublicKey,
  vaultPda: PublicKey,
  queuePda: PublicKey
): TransactionInstruction {
  // InitializeQueue Accounts order: payer, vault (read), queue (init), system_program.
  const data = Buffer.concat([
    discriminator("initialize_queue"),
    u64(POOL_ID),
  ]);
  return new TransactionInstruction({
    programId: VAULT_PROGRAM,
    keys: [
      { pubkey: payer, isSigner: true, isWritable: true },
      { pubkey: vaultPda, isSigner: false, isWritable: false },
      { pubkey: queuePda, isSigner: false, isWritable: true },
      { pubkey: SystemProgram.programId, isSigner: false, isWritable: false },
    ],
    data,
  });
}

// =============================================================================
// Main
// =============================================================================

function loadKeypair(): Keypair {
  const path = process.env.SOLANA_KEYPAIR ?? join(homedir(), ".config/solana/id.json");
  const secret = JSON.parse(readFileSync(path, "utf8"));
  return Keypair.fromSecretKey(Uint8Array.from(secret));
}

async function sendIx(
  connection: Connection,
  payer: Keypair,
  ix: TransactionInstruction,
  label: string
): Promise<string> {
  const tx = new Transaction().add(ix);
  tx.feePayer = payer.publicKey;
  const { blockhash } = await connection.getLatestBlockhash();
  tx.recentBlockhash = blockhash;
  console.log(`\n==> ${label}`);
  const sig = await sendAndConfirmTransaction(connection, tx, [payer], {
    commitment: "confirmed",
    preflightCommitment: "confirmed",
  });
  console.log(`    tx: ${sig}`);
  console.log(`    explorer: https://explorer.solana.com/tx/${sig}?cluster=devnet`);
  return sig;
}

async function main() {
  const payer = loadKeypair();
  const connection = new Connection(RPC, "confirmed");
  console.log(`Deployer:  ${payer.publicKey.toBase58()}`);
  console.log(`Balance:   ${((await connection.getBalance(payer.publicKey)) / 1e9).toFixed(4)} SOL`);
  console.log(`Pool ID:   ${POOL_ID}`);

  const [mandatePda, mandateBump] = deriveMandate();
  const [sharesStatePda, sharesBump] = deriveSharesState();
  const [vaultPda, vaultBump] = deriveVault();
  const [usdcVaultPda, usdcVaultBump] = deriveUsdcVault();
  const [windowPda, windowBump] = deriveVaultWindow();
  const [queuePda, queueBump] = deriveVaultQueue();

  console.log("\nPDAs:");
  console.log(`  mandate:      ${mandatePda.toBase58()}  (bump ${mandateBump})`);
  console.log(`  shares_state: ${sharesStatePda.toBase58()}  (bump ${sharesBump})`);
  console.log(`  vault:        ${vaultPda.toBase58()}  (bump ${vaultBump})`);
  console.log(`  usdc_vault:   ${usdcVaultPda.toBase58()}  (bump ${usdcVaultBump})`);
  console.log(`  window:       ${windowPda.toBase58()}  (bump ${windowBump})`);
  console.log(`  queue:        ${queuePda.toBase58()}  (bump ${queueBump})`);

  // Idempotency: if an account already exists, skip the corresponding init.
  const exists = async (pk: PublicKey) =>
    (await connection.getAccountInfo(pk)) !== null;

  // 1. Mandate
  if (await exists(mandatePda)) {
    console.log("\n==> [1/5] mandate.initialize — SKIPPED (already exists)");
  } else {
    await sendIx(
      connection,
      payer,
      ixMandateInitialize(payer.publicKey, payer.publicKey, mandatePda),
      "[1/5] mandate.initialize"
    );
  }

  // 2. Shares (bound to vault PDA — must derive vault first, but no account creation yet)
  if (await exists(sharesStatePda)) {
    console.log("\n==> [2/5] shares.initialize — SKIPPED (already exists)");
  } else {
    await sendIx(
      connection,
      payer,
      ixSharesInitialize(payer.publicKey, sharesStatePda, vaultPda),
      "[2/5] shares.initialize"
    );
  }

  // 3. Vault (Vault + UsdcVault)
  if (await exists(vaultPda)) {
    console.log("\n==> [3/5] vault.initialize — SKIPPED (already exists)");
  } else {
    await sendIx(
      connection,
      payer,
      ixVaultInitialize(
        payer.publicKey,
        vaultPda,
        usdcVaultPda,
        payer.publicKey, // manager — PoC stand-in
        mandatePda,
        sharesStatePda
      ),
      "[3/5] vault.initialize"
    );
  }

  // 4. Vault window
  if (await exists(windowPda)) {
    console.log("\n==> [4/5] vault.initialize_window — SKIPPED (already exists)");
  } else {
    await sendIx(
      connection,
      payer,
      ixVaultInitializeWindow(payer.publicKey, vaultPda, windowPda),
      "[4/5] vault.initialize_window"
    );
  }

  // 5. Vault queue
  if (await exists(queuePda)) {
    console.log("\n==> [5/5] vault.initialize_queue — SKIPPED (already exists)");
  } else {
    await sendIx(
      connection,
      payer,
      ixVaultInitializeQueue(payer.publicKey, vaultPda, queuePda),
      "[5/5] vault.initialize_queue"
    );
  }

  // Write pool config for the frontend.
  const configPath = join(
    __dirname,
    "..",
    "..",
    "frontend",
    "lib",
    "pool-config.json"
  );
  mkdirSync(dirname(configPath), { recursive: true });
  const config = {
    cluster: "devnet",
    poolId: POOL_ID.toString(),
    baseAsset: WSOL_MINT.toBase58(),
    programs: {
      mandate: MANDATE_PROGRAM.toBase58(),
      shares: SHARES_PROGRAM.toBase58(),
      positionNft: POSITION_NFT_PROGRAM.toBase58(),
      vault: VAULT_PROGRAM.toBase58(),
    },
    pdas: {
      mandate: mandatePda.toBase58(),
      sharesState: sharesStatePda.toBase58(),
      vault: vaultPda.toBase58(),
      usdcVault: usdcVaultPda.toBase58(),
      vaultWindow: windowPda.toBase58(),
      vaultQueue: queuePda.toBase58(),
    },
    deployer: payer.publicKey.toBase58(),
    initializedAt: new Date().toISOString(),
  };
  writeFileSync(configPath, JSON.stringify(config, null, 2) + "\n");
  console.log(`\n==> Wrote pool config to ${configPath}`);

  console.log("\n==> Pool 1 initialized end-to-end. Verify on Solana Explorer:");
  console.log(`    https://explorer.solana.com/address/${vaultPda.toBase58()}?cluster=devnet`);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
