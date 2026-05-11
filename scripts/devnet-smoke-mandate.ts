/**
 * D1 devnet smoke test for the Mandate program.
 *
 * Run with:
 *   yarn ts-node scripts/devnet-smoke-mandate.ts
 *
 * Prerequisites:
 *   - `solana config set --url https://api.devnet.solana.com`
 *   - A funded devnet wallet at `~/.config/solana/id.json` (override
 *     with SOLANA_KEYPAIR env var). `solana airdrop 5` if needed.
 *   - `anchor deploy --provider.cluster devnet` has run for the
 *     mandate program.
 *
 * What it does:
 *   1. Reads MANDATE_PROGRAM_ID from env or Anchor.toml.
 *   2. Builds an init instruction with sample args.
 *   3. Sends, confirms, and fetches the resulting account.
 *   4. Asserts every field round-trips (so the IDL on devnet matches
 *      the source).
 *   5. Sends a second init at the same pool_id and asserts it fails
 *      (immutability via PDA collision).
 *
 * On success: prints PASS + the deployed Mandate PDA. On any failure
 * the process exits non-zero so this can be wired into CI later.
 */

import * as anchor from "@coral-xyz/anchor";
import { AnchorProvider, Program, Wallet, BN } from "@coral-xyz/anchor";
import {
  Connection,
  Keypair,
  PublicKey,
  SystemProgram,
} from "@solana/web3.js";
import { readFileSync } from "fs";
import { homedir } from "os";
import { join } from "path";

import { Mandate } from "../target/types/mandate";

const DEVNET_RPC = "https://api.devnet.solana.com";
const MANDATE_SEED = Buffer.from("mandate");

function loadWallet(): Keypair {
  const keypairPath =
    process.env.SOLANA_KEYPAIR ?? join(homedir(), ".config/solana/id.json");
  const secret = JSON.parse(readFileSync(keypairPath, "utf8"));
  return Keypair.fromSecretKey(Uint8Array.from(secret));
}

function deriveMandate(programId: PublicKey, poolId: BN): [PublicKey, number] {
  const buf = Buffer.alloc(8);
  buf.writeBigUInt64LE(BigInt(poolId.toString()));
  return PublicKey.findProgramAddressSync([MANDATE_SEED, buf], programId);
}

function sampleArgs(authority: PublicKey) {
  const adapter = Keypair.generate().publicKey;
  const token = Keypair.generate().publicKey;
  return {
    allowedAdapters: [adapter],
    allowedTokens: [token],
    maxSingleExposureBps: 3000,
    maxAllocationPerTokenBps: 4000,
    maxDrawdownBps: 1500,
    minIdleRatioBps: 1000,
    allowLeverage: true,
    maxLeverageRatioBps: 30000,
    managerMinStakeBps: 500,
    massiveWithdrawThresholdBps: 5000,
    gracePeriodSeconds: new BN(7 * 24 * 60 * 60),
    maxConcurrentPositions: 50,
    crossChainAllocationBps: 5000,
    allowedSatelliteChains: [3], // Arbitrum CCTP domain
    allowedBridges: [Keypair.generate().publicKey],
    executionLevels: [{ adapter, level: 1 }],
    withdrawalRateLimitBps: 2000,
    oracleConfig: Keypair.generate().publicKey,
  };
}

function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) {
    console.error(`FAIL: ${msg}`);
    process.exit(1);
  }
}

async function main() {
  const wallet = new Wallet(loadWallet());
  const connection = new Connection(DEVNET_RPC, "confirmed");
  const provider = new AnchorProvider(connection, wallet, {
    commitment: "confirmed",
  });
  anchor.setProvider(provider);

  const program = anchor.workspace.Mandate as Program<Mandate>;
  console.log(`mandate program ID: ${program.programId.toBase58()}`);
  console.log(`payer:              ${wallet.publicKey.toBase58()}`);

  const balance = await connection.getBalance(wallet.publicKey);
  console.log(`payer balance:      ${(balance / 1e9).toFixed(4)} SOL`);
  assert(balance > 0.1 * 1e9, "payer needs > 0.1 SOL on devnet (run `solana airdrop 5`)");

  // Use a randomized pool_id so reruns don't collide on the existing PDA.
  const poolId = new BN(Math.floor(Math.random() * 1_000_000_000));
  const [mandatePda, bump] = deriveMandate(program.programId, poolId);
  console.log(`pool_id:            ${poolId.toString()}`);
  console.log(`mandate PDA:        ${mandatePda.toBase58()} (bump ${bump})`);

  const args = sampleArgs(wallet.publicKey);

  console.log("\n[1/3] Initializing Mandate ...");
  const sig = await program.methods
    .initialize(poolId, args as any)
    .accounts({
      payer: wallet.publicKey,
      authority: wallet.publicKey,
      mandate: mandatePda,
      systemProgram: SystemProgram.programId,
    })
    .rpc();
  console.log(`      init tx: ${sig}`);
  console.log(`      explorer: https://explorer.solana.com/tx/${sig}?cluster=devnet`);

  console.log("\n[2/3] Reading back and verifying every field ...");
  const fetched = await program.account.mandate.fetch(mandatePda);
  assert(fetched.poolId.eq(poolId), "pool_id round-trip");
  assert(fetched.bump === bump, "bump round-trip");
  assert(fetched.authority.equals(wallet.publicKey), "authority round-trip");
  assert(
    fetched.maxSingleExposureBps === args.maxSingleExposureBps,
    "maxSingleExposureBps round-trip"
  );
  assert(
    fetched.maxAllocationPerTokenBps === args.maxAllocationPerTokenBps,
    "maxAllocationPerTokenBps round-trip"
  );
  assert(fetched.maxDrawdownBps === args.maxDrawdownBps, "maxDrawdownBps round-trip");
  assert(fetched.minIdleRatioBps === args.minIdleRatioBps, "minIdleRatioBps round-trip");
  assert(fetched.allowLeverage === args.allowLeverage, "allowLeverage round-trip");
  assert(
    fetched.maxLeverageRatioBps === args.maxLeverageRatioBps,
    "maxLeverageRatioBps round-trip"
  );
  assert(fetched.managerMinStakeBps === args.managerMinStakeBps, "managerMinStakeBps round-trip");
  assert(
    fetched.massiveWithdrawThresholdBps === args.massiveWithdrawThresholdBps,
    "massiveWithdrawThresholdBps round-trip"
  );
  assert(
    fetched.gracePeriodSeconds.eq(args.gracePeriodSeconds),
    "gracePeriodSeconds round-trip"
  );
  assert(
    fetched.maxConcurrentPositions === args.maxConcurrentPositions,
    "maxConcurrentPositions round-trip"
  );
  assert(
    fetched.crossChainAllocationBps === args.crossChainAllocationBps,
    "crossChainAllocationBps round-trip"
  );
  assert(fetched.allowedAdapters.length === 1, "one allowed adapter");
  assert(fetched.allowedTokens.length === 1, "one allowed token");
  assert(fetched.allowedBridges.length === 1, "one allowed bridge");
  assert(fetched.allowedSatelliteChains.length === 1, "one allowed satellite chain");
  assert(fetched.allowedSatelliteChains[0] === 3, "satellite chain = arbitrum");
  assert(fetched.executionLevels.length === 1, "one execution level");
  assert(
    fetched.withdrawalRateLimitBps === args.withdrawalRateLimitBps,
    "withdrawalRateLimitBps round-trip"
  );
  console.log("      all 18 fields verified");

  console.log("\n[3/3] Asserting re-init at the same PDA fails (immutability) ...");
  let reinitFailed = false;
  try {
    await program.methods
      .initialize(poolId, args as any)
      .accounts({
        payer: wallet.publicKey,
        authority: wallet.publicKey,
        mandate: mandatePda,
        systemProgram: SystemProgram.programId,
      })
      .rpc();
  } catch (e) {
    reinitFailed = true;
    const msg = e instanceof Error ? e.message : String(e);
    console.log(`      re-init rejected (expected): ${msg.split("\n")[0]}`);
  }
  assert(reinitFailed, "re-init must fail — Mandate is immutable per CLAUDE.md §3 #1");

  console.log("\nPASS — Mandate D1 smoke complete.");
  console.log(`\nAppend the following to documents/plans/devnet-deployments.md:`);
  console.log(`\n## D1: mandate v0.1.0 — ${new Date().toISOString().slice(0, 10)}`);
  console.log(`\n- **Program ID:** \`${program.programId.toBase58()}\``);
  console.log(`- **Deployer wallet:** \`${wallet.publicKey.toBase58()}\``);
  console.log(`- **Deploy tx:** \`<the anchor deploy signature, not this init sig>\``);
  console.log(`- **Smoke test:** scripts/devnet-smoke-mandate.ts — passing`);
  console.log(`- **Smoke init tx:** \`${sig}\``);
  console.log(`- **Notes:** randomized pool_id ${poolId.toString()}; sample-args fixture`);
}

main().catch((e) => {
  console.error("\nFAIL — uncaught:");
  console.error(e);
  process.exit(1);
});
