import * as anchor from "@coral-xyz/anchor";
import { Program, BN } from "@coral-xyz/anchor";
import { PublicKey, Keypair, SystemProgram } from "@solana/web3.js";
import { expect } from "chai";

import { PositionNft } from "../target/types/position_nft";

const POSITION_DATA_SEED = Buffer.from("position-data");

function poolIdBuf(poolId: BN): Buffer {
  const buf = Buffer.alloc(8);
  buf.writeBigUInt64LE(BigInt(poolId.toString()));
  return buf;
}

function derivePositionData(
  programId: PublicKey,
  poolId: BN,
  investor: PublicKey
): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [POSITION_DATA_SEED, poolIdBuf(poolId), investor.toBuffer()],
    programId
  );
}

function buildArgs(opts: {
  newShares: bigint;
  depositAmount: bigint;
  currentShareValue: bigint;
  isManager?: boolean;
  referrer?: PublicKey;
}) {
  return {
    newShares: new BN(opts.newShares.toString()),
    depositAmount: new BN(opts.depositAmount.toString()),
    currentShareValue: new BN(opts.currentShareValue.toString()),
    referrer: opts.referrer ?? PublicKey.default,
    isManager: opts.isManager ?? false,
    managerFreezeUntil: new BN(0),
  };
}

describe("position-nft (Phase 1: PDA-only; mpl-core deferred to Phase 1.5)", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const program = anchor.workspace.PositionNft as Program<PositionNft>;
  const vault = Keypair.generate();
  const investor = Keypair.generate();

  describe("initialize_position", () => {
    it("creates PositionData PDA on first deposit", async () => {
      const poolId = new BN(2001);
      const [pd] = derivePositionData(program.programId, poolId, investor.publicKey);

      await program.methods
        .initializePosition(
          poolId,
          buildArgs({
            newShares: 1_000_000n,
            depositAmount: 100n * 1_000_000n,
            currentShareValue: 1_000_000_000n,
          }) as any
        )
        .accounts({
          payer: provider.wallet.publicKey,
          vault: vault.publicKey,
          investor: investor.publicKey,
          positionData: pd,
          systemProgram: SystemProgram.programId,
        })
        .signers([vault])
        .rpc();

      const data = await program.account.positionData.fetch(pd);
      expect(data.poolId.toString()).to.equal("2001");
      expect(data.shares.toString()).to.equal("1000000");
      expect(data.principalDeposited.toString()).to.equal((100n * 1_000_000n).toString());
      expect(data.yieldEntryPoint.toString()).to.equal("1000000000");
      expect(data.investor.toBase58()).to.equal(investor.publicKey.toBase58());
      expect(data.vault.toBase58()).to.equal(vault.publicKey.toBase58());
      // Phase 1: asset is a placeholder (Pubkey::default) until mpl-core lands.
      expect(data.asset.toBase58()).to.equal(PublicKey.default.toBase58());
      expect(data.isManager).to.equal(false);
    });

    it("rejects re-init at the same (pool_id, investor)", async () => {
      const poolId = new BN(2001);
      const [pd] = derivePositionData(program.programId, poolId, investor.publicKey);

      let threw = false;
      try {
        await program.methods
          .initializePosition(
            poolId,
            buildArgs({
              newShares: 1n,
              depositAmount: 1n,
              currentShareValue: 1_000_000_000n,
            }) as any
          )
          .accounts({
            payer: provider.wallet.publicKey,
            vault: vault.publicKey,
            investor: investor.publicKey,
            positionData: pd,
            systemProgram: SystemProgram.programId,
          })
          .signers([vault])
          .rpc();
      } catch (_) {
        threw = true;
      }
      expect(threw, "second init at same PDA must fail").to.be.true;
    });
  });

  describe("increment_position", () => {
    it("aggregates principal + lifts yield_entry_point on subsequent deposit", async () => {
      const poolId = new BN(2002);
      const investor2 = Keypair.generate();
      const [pd] = derivePositionData(program.programId, poolId, investor2.publicKey);

      // First deposit at NAV=1.0 (entry=1_000_000_000)
      await program.methods
        .initializePosition(
          poolId,
          buildArgs({
            newShares: 1_000_000n,
            depositAmount: 100n * 1_000_000n,
            currentShareValue: 1_000_000_000n,
          }) as any
        )
        .accounts({
          payer: provider.wallet.publicKey,
          vault: vault.publicKey,
          investor: investor2.publicKey,
          positionData: pd,
          systemProgram: SystemProgram.programId,
        })
        .signers([vault])
        .rpc();

      // Second deposit at NAV=1.2 (current=1_200_000_000), same shares
      await program.methods
        .incrementPosition(
          poolId,
          new BN(1_000_000),
          new BN(120 * 1_000_000),
          new BN(1_200_000_000)
        )
        .accounts({
          vault: vault.publicKey,
          investor: investor2.publicKey,
          positionData: pd,
        })
        .signers([vault])
        .rpc();

      const data = await program.account.positionData.fetch(pd);
      expect(data.shares.toString()).to.equal("2000000");
      expect(data.principalDeposited.toString()).to.equal((220n * 1_000_000n).toString());
      // Weighted average of 1.0 and 1.2 with equal share weights = 1.1
      expect(data.yieldEntryPoint.toString()).to.equal("1100000000");
    });

    it("rejects unauthorized vault signer", async () => {
      const poolId = new BN(2002);
      const investor2 = Keypair.generate();
      const [pd] = derivePositionData(program.programId, poolId, investor2.publicKey);

      const wrong = Keypair.generate();
      let threw = false;
      try {
        await program.methods
          .incrementPosition(poolId, new BN(1), new BN(1), new BN(1))
          .accounts({
            vault: wrong.publicKey,
            investor: investor2.publicKey,
            positionData: pd,
          })
          .signers([wrong])
          .rpc();
      } catch (_) {
        threw = true;
      }
      expect(threw).to.be.true;
    });
  });

  describe("decrement_position + burn_position lifecycle", () => {
    it("partial decrement keeps entry, full decrement + burn closes account", async () => {
      const poolId = new BN(2003);
      const investor3 = Keypair.generate();
      const [pd] = derivePositionData(program.programId, poolId, investor3.publicKey);

      await program.methods
        .initializePosition(
          poolId,
          buildArgs({
            newShares: 1_000_000n,
            depositAmount: 100n * 1_000_000n,
            currentShareValue: 1_000_000_000n,
          }) as any
        )
        .accounts({
          payer: provider.wallet.publicKey,
          vault: vault.publicKey,
          investor: investor3.publicKey,
          positionData: pd,
          systemProgram: SystemProgram.programId,
        })
        .signers([vault])
        .rpc();

      // Partial: burn half the shares, return half the principal
      await program.methods
        .decrementPosition(poolId, new BN(500_000), new BN(50 * 1_000_000))
        .accounts({
          vault: vault.publicKey,
          investor: investor3.publicKey,
          positionData: pd,
        })
        .signers([vault])
        .rpc();

      const partial = await program.account.positionData.fetch(pd);
      expect(partial.shares.toString()).to.equal("500000");
      expect(partial.principalDeposited.toString()).to.equal((50n * 1_000_000n).toString());
      expect(partial.yieldEntryPoint.toString()).to.equal("1000000000");

      // burn_position must reject when shares != 0
      let threwOnEarlyBurn = false;
      try {
        await program.methods
          .burnPosition(poolId)
          .accounts({
            payer: provider.wallet.publicKey,
            vault: vault.publicKey,
            investor: investor3.publicKey,
            positionData: pd,
          })
          .signers([vault])
          .rpc();
      } catch (_) {
        threwOnEarlyBurn = true;
      }
      expect(threwOnEarlyBurn, "burn must reject when shares > 0").to.be.true;

      // Full decrement
      await program.methods
        .decrementPosition(poolId, new BN(500_000), new BN(50 * 1_000_000))
        .accounts({
          vault: vault.publicKey,
          investor: investor3.publicKey,
          positionData: pd,
        })
        .signers([vault])
        .rpc();

      // Now burn — succeeds, account is closed
      await program.methods
        .burnPosition(poolId)
        .accounts({
          payer: provider.wallet.publicKey,
          vault: vault.publicKey,
          investor: investor3.publicKey,
          positionData: pd,
        })
        .signers([vault])
        .rpc();

      // Verify PositionData is closed (fetch should fail)
      let stillExists = true;
      try {
        await program.account.positionData.fetch(pd);
      } catch (_) {
        stillExists = false;
      }
      expect(stillExists, "PositionData must be closed after burn").to.equal(false);
    });
  });

  describe("collect_yield", () => {
    it("computes pending and resets entry point to current share value", async () => {
      const poolId = new BN(2004);
      const investor4 = Keypair.generate();
      const [pd] = derivePositionData(program.programId, poolId, investor4.publicKey);

      await program.methods
        .initializePosition(
          poolId,
          buildArgs({
            newShares: 1_000_000n,
            depositAmount: 100n * 1_000_000n,
            currentShareValue: 1_000_000_000n,
          }) as any
        )
        .accounts({
          payer: provider.wallet.publicKey,
          vault: vault.publicKey,
          investor: investor4.publicKey,
          positionData: pd,
          systemProgram: SystemProgram.programId,
        })
        .signers([vault])
        .rpc();

      // Collect at NAV=1.1 (10% growth) — pending = 100_000 (1M shares × 0.1 / SCALE)
      await program.methods
        .collectYield(poolId, new BN(1_100_000_000))
        .accounts({
          vault: vault.publicKey,
          investor: investor4.publicKey,
          positionData: pd,
        })
        .signers([vault])
        .rpc();

      const data = await program.account.positionData.fetch(pd);
      expect(data.yieldEntryPoint.toString()).to.equal("1100000000");
    });
  });
});
