import * as anchor from "@coral-xyz/anchor";
import { Program, BN } from "@coral-xyz/anchor";
import { PublicKey, Keypair } from "@solana/web3.js";
import { expect } from "chai";

import { Mandate } from "../target/types/mandate";

const MANDATE_SEED = Buffer.from("mandate");

function deriveMandate(programId: PublicKey, poolId: BN): [PublicKey, number] {
  const poolIdBuf = Buffer.alloc(8);
  poolIdBuf.writeBigUInt64LE(BigInt(poolId.toString()));
  return PublicKey.findProgramAddressSync(
    [MANDATE_SEED, poolIdBuf],
    programId
  );
}

function sampleArgs() {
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

describe("mandate", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const program = anchor.workspace.Mandate as Program<Mandate>;
  const authority = Keypair.generate().publicKey;

  it("initializes a Mandate at the canonical PDA", async () => {
    const poolId = new BN(1);
    const [mandatePda] = deriveMandate(program.programId, poolId);
    const args = sampleArgs();

    await program.methods
      .initialize(poolId, args as any)
      .accounts({
        payer: provider.wallet.publicKey,
        authority,
        mandate: mandatePda,
        systemProgram: anchor.web3.SystemProgram.programId,
      })
      .rpc();

    const mandate = await program.account.mandate.fetch(mandatePda);
    expect(mandate.poolId.toString()).to.equal("1");
    expect(mandate.maxSingleExposureBps).to.equal(3000);
    expect(mandate.allowedAdapters.length).to.equal(1);
    expect(mandate.allowLeverage).to.equal(true);
    expect(mandate.maxLeverageRatioBps).to.equal(30000);
  });

  it("rejects re-initialization at the same PDA (immutability)", async () => {
    const poolId = new BN(1);
    const [mandatePda] = deriveMandate(program.programId, poolId);
    const args = sampleArgs();

    let threw = false;
    try {
      await program.methods
        .initialize(poolId, args as any)
        .accounts({
          payer: provider.wallet.publicKey,
          authority,
          mandate: mandatePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();
    } catch (_) {
      threw = true;
    }
    expect(threw, "second init must fail — Mandate is immutable").to.be.true;
  });

  it("rejects empty whitelists", async () => {
    const poolId = new BN(2);
    const [mandatePda] = deriveMandate(program.programId, poolId);
    const args = { ...sampleArgs(), allowedAdapters: [] };

    let threw = false;
    try {
      await program.methods
        .initialize(poolId, args as any)
        .accounts({
          payer: provider.wallet.publicKey,
          authority,
          mandate: mandatePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();
    } catch (_) {
      threw = true;
    }
    expect(threw).to.be.true;
  });

  it("rejects bps fields above 10_000", async () => {
    const poolId = new BN(3);
    const [mandatePda] = deriveMandate(program.programId, poolId);
    const args = { ...sampleArgs(), maxDrawdownBps: 10001 };

    let threw = false;
    try {
      await program.methods
        .initialize(poolId, args as any)
        .accounts({
          payer: provider.wallet.publicKey,
          authority,
          mandate: mandatePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();
    } catch (_) {
      threw = true;
    }
    expect(threw).to.be.true;
  });

  it("rejects leverage > 1x when allowLeverage = false", async () => {
    const poolId = new BN(4);
    const [mandatePda] = deriveMandate(program.programId, poolId);
    const args = {
      ...sampleArgs(),
      allowLeverage: false,
      maxLeverageRatioBps: 20000,
    };

    let threw = false;
    try {
      await program.methods
        .initialize(poolId, args as any)
        .accounts({
          payer: provider.wallet.publicKey,
          authority,
          mandate: mandatePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();
    } catch (_) {
      threw = true;
    }
    expect(threw).to.be.true;
  });
});
