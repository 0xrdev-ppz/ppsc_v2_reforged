import * as anchor from "@coral-xyz/anchor";
import { Program, BN } from "@coral-xyz/anchor";
import { PublicKey, Keypair } from "@solana/web3.js";
import { expect } from "chai";

import { Shares } from "../target/types/shares";

const SHARES_SEED = Buffer.from("shares");
const USDC_DECIMALS_FACTOR = 1_000_000n;
const VIRTUAL_OFFSET_SHARES = 1_000n;
const DEAD_SHARES = USDC_DECIMALS_FACTOR;
const MIN_FIRST_DEPOSIT = 100n * USDC_DECIMALS_FACTOR;

function poolIdBuf(poolId: BN): Buffer {
  const buf = Buffer.alloc(8);
  buf.writeBigUInt64LE(BigInt(poolId.toString()));
  return buf;
}

function deriveSharesState(programId: PublicKey, poolId: BN): [PublicKey, number] {
  return PublicKey.findProgramAddressSync([SHARES_SEED, poolIdBuf(poolId)], programId);
}

describe("shares", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const program = anchor.workspace.Shares as Program<Shares>;

  // Mock "vault" — in production this is a PDA from the Vault program. For
  // unit testing the Shares Manager in isolation, a Keypair signer suffices.
  const vault = Keypair.generate();

  describe("initialize", () => {
    it("creates SharesState at canonical PDA with zero state", async () => {
      const poolId = new BN(1001);
      const [statePda] = deriveSharesState(program.programId, poolId);

      await program.methods
        .initialize(poolId, vault.publicKey)
        .accounts({
          payer: provider.wallet.publicKey,
          state: statePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();

      const state = await program.account.sharesState.fetch(statePda);
      expect(state.poolId.toString()).to.equal("1001");
      expect(state.vault.toBase58()).to.equal(vault.publicKey.toBase58());
      expect(state.totalShares.toString()).to.equal("0");
      expect(state.totalAssets.toString()).to.equal("0");
      expect(state.principalPool.toString()).to.equal("0");
      expect(state.yieldPool.toString()).to.equal("0");
      expect(state.deadShares.toString()).to.equal("0");
    });

    it("rejects re-init at the same pool_id", async () => {
      const poolId = new BN(1001);
      const [statePda] = deriveSharesState(program.programId, poolId);

      let threw = false;
      try {
        await program.methods
          .initialize(poolId, vault.publicKey)
          .accounts({
            payer: provider.wallet.publicKey,
            state: statePda,
            systemProgram: anchor.web3.SystemProgram.programId,
          })
          .rpc();
      } catch (_) {
        threw = true;
      }
      expect(threw, "second init must fail").to.be.true;
    });
  });

  describe("apply_deposit", () => {
    let poolId: BN;
    let statePda: PublicKey;

    beforeEach(async () => {
      poolId = new BN(Math.floor(Math.random() * 1_000_000) + 2000);
      [statePda] = deriveSharesState(program.programId, poolId);
      await program.methods
        .initialize(poolId, vault.publicKey)
        .accounts({
          payer: provider.wallet.publicKey,
          state: statePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();
    });

    it("first deposit at minimum mints user shares + dead shares", async () => {
      const amount = new BN(MIN_FIRST_DEPOSIT.toString());
      await program.methods
        .applyDeposit(poolId, amount)
        .accounts({ state: statePda, vault: vault.publicKey })
        .signers([vault])
        .rpc();

      const state = await program.account.sharesState.fetch(statePda);
      const expectedTotal = MIN_FIRST_DEPOSIT * VIRTUAL_OFFSET_SHARES;
      expect(state.totalShares.toString()).to.equal(expectedTotal.toString());
      expect(state.deadShares.toString()).to.equal(DEAD_SHARES.toString());
      expect(state.totalAssets.toString()).to.equal(MIN_FIRST_DEPOSIT.toString());
      expect(state.principalPool.toString()).to.equal(MIN_FIRST_DEPOSIT.toString());
    });

    it("first deposit below minimum reverts", async () => {
      const amount = new BN((MIN_FIRST_DEPOSIT - 1n).toString());
      let threw = false;
      try {
        await program.methods
          .applyDeposit(poolId, amount)
          .accounts({ state: statePda, vault: vault.publicKey })
          .signers([vault])
          .rpc();
      } catch (_) {
        threw = true;
      }
      expect(threw, "deposit below minimum must revert").to.be.true;
    });

    it("subsequent deposit mints proportional shares", async () => {
      const first = new BN(MIN_FIRST_DEPOSIT.toString());
      await program.methods
        .applyDeposit(poolId, first)
        .accounts({ state: statePda, vault: vault.publicKey })
        .signers([vault])
        .rpc();
      const stateAfterFirst = await program.account.sharesState.fetch(statePda);

      const second = new BN(MIN_FIRST_DEPOSIT.toString());
      await program.methods
        .applyDeposit(poolId, second)
        .accounts({ state: statePda, vault: vault.publicKey })
        .signers([vault])
        .rpc();
      const stateAfterSecond = await program.account.sharesState.fetch(statePda);

      // Second deposit shares should be very close to first deposit's user shares.
      const firstUserShares = BigInt(stateAfterFirst.totalShares.toString()) - DEAD_SHARES;
      const secondShares =
        BigInt(stateAfterSecond.totalShares.toString()) -
        BigInt(stateAfterFirst.totalShares.toString());
      const diff = firstUserShares > secondShares ? firstUserShares - secondShares : secondShares - firstUserShares;
      // Tolerance: 0.01% (virtual-offset rounding)
      expect(diff < firstUserShares / 10_000n, `diff=${diff} too large`).to.be.true;
    });

    it("rejects unauthorized vault signer", async () => {
      const wrong = Keypair.generate();
      let threw = false;
      try {
        await program.methods
          .applyDeposit(poolId, new BN(MIN_FIRST_DEPOSIT.toString()))
          .accounts({ state: statePda, vault: wrong.publicKey })
          .signers([wrong])
          .rpc();
      } catch (_) {
        threw = true;
      }
      expect(threw, "wrong vault signer must be rejected by has_one").to.be.true;
    });
  });

  describe("apply_withdraw + sync_yield round-trip", () => {
    it("deposit → sync 10% yield → partial withdraw returns appreciated value", async () => {
      const poolId = new BN(Math.floor(Math.random() * 1_000_000) + 5000);
      const [statePda] = deriveSharesState(program.programId, poolId);
      await program.methods
        .initialize(poolId, vault.publicKey)
        .accounts({
          payer: provider.wallet.publicKey,
          state: statePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();

      // Deposit 1000 USDC
      const deposit = new BN((1000n * USDC_DECIMALS_FACTOR).toString());
      await program.methods
        .applyDeposit(poolId, deposit)
        .accounts({ state: statePda, vault: vault.publicKey })
        .signers([vault])
        .rpc();

      // Manager reports 10% yield: total_assets goes from 1000 → 1100 USDC
      const newTotal = new BN((1100n * USDC_DECIMALS_FACTOR).toString());
      await program.methods
        .syncYield(poolId, newTotal)
        .accounts({ state: statePda, vault: vault.publicKey })
        .signers([vault])
        .rpc();

      const stateAfterSync = await program.account.sharesState.fetch(statePda);
      expect(stateAfterSync.totalAssets.toString()).to.equal(newTotal.toString());
      expect(stateAfterSync.yieldPool.toString()).to.equal((100n * USDC_DECIMALS_FACTOR).toString());

      // Withdraw half the user's shares
      const userShares =
        BigInt(stateAfterSync.totalShares.toString()) - DEAD_SHARES;
      const burnShares = new BN((userShares / 2n).toString());
      await program.methods
        .applyWithdraw(poolId, burnShares)
        .accounts({ state: statePda, vault: vault.publicKey })
        .signers([vault])
        .rpc();

      const stateAfterWithdraw = await program.account.sharesState.fetch(statePda);
      // Half of 1100 USDC is 550, ±1 USDC tolerance for virtual-offset rounding
      const newAssets = BigInt(stateAfterWithdraw.totalAssets.toString());
      const released = 1100n * USDC_DECIMALS_FACTOR - newAssets;
      const expectedReleased = 550n * USDC_DECIMALS_FACTOR;
      const diff = released > expectedReleased ? released - expectedReleased : expectedReleased - released;
      expect(diff < USDC_DECIMALS_FACTOR, `released=${released} expected≈${expectedReleased}`).to.be.true;
    });

    it("sync_yield refusing principal loss", async () => {
      const poolId = new BN(Math.floor(Math.random() * 1_000_000) + 7000);
      const [statePda] = deriveSharesState(program.programId, poolId);
      await program.methods
        .initialize(poolId, vault.publicKey)
        .accounts({
          payer: provider.wallet.publicKey,
          state: statePda,
          systemProgram: anchor.web3.SystemProgram.programId,
        })
        .rpc();
      await program.methods
        .applyDeposit(poolId, new BN((1000n * USDC_DECIMALS_FACTOR).toString()))
        .accounts({ state: statePda, vault: vault.publicKey })
        .signers([vault])
        .rpc();

      // Try to sync to a value below principal_pool — must revert.
      let threw = false;
      try {
        await program.methods
          .syncYield(poolId, new BN((900n * USDC_DECIMALS_FACTOR).toString()))
          .accounts({ state: statePda, vault: vault.publicKey })
          .signers([vault])
          .rpc();
      } catch (_) {
        threw = true;
      }
      expect(threw, "sync below principal must revert (no implicit loss path)").to.be.true;
    });
  });
});
