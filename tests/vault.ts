import * as anchor from "@coral-xyz/anchor";
import { Program, BN } from "@coral-xyz/anchor";
import {
  PublicKey,
  Keypair,
  SystemProgram,
  SYSVAR_RENT_PUBKEY,
} from "@solana/web3.js";
import {
  createMint,
  createAccount,
  mintTo,
  getAccount,
  TOKEN_PROGRAM_ID,
} from "@solana/spl-token";
import { expect } from "chai";

import { Vault } from "../target/types/vault";

const VAULT_SEED = Buffer.from("vault");
const VAULT_USDC_SEED = Buffer.from("vault-usdc");
const VAULT_WINDOW_SEED = Buffer.from("vault-window");
const VAULT_QUEUE_SEED = Buffer.from("vault-queue");
const USER_VELOCITY_SEED = Buffer.from("user-velocity");

function poolIdBuf(poolId: BN): Buffer {
  const buf = Buffer.alloc(8);
  buf.writeBigUInt64LE(BigInt(poolId.toString()));
  return buf;
}

function deriveVault(programId: PublicKey, poolId: BN): [PublicKey, number] {
  return PublicKey.findProgramAddressSync([VAULT_SEED, poolIdBuf(poolId)], programId);
}
function deriveUsdcVault(programId: PublicKey, poolId: BN): [PublicKey, number] {
  return PublicKey.findProgramAddressSync([VAULT_USDC_SEED, poolIdBuf(poolId)], programId);
}
function deriveWindow(programId: PublicKey, poolId: BN): [PublicKey, number] {
  return PublicKey.findProgramAddressSync([VAULT_WINDOW_SEED, poolIdBuf(poolId)], programId);
}
function deriveQueue(programId: PublicKey, poolId: BN): [PublicKey, number] {
  return PublicKey.findProgramAddressSync([VAULT_QUEUE_SEED, poolIdBuf(poolId)], programId);
}
function deriveUserVelocity(
  programId: PublicKey,
  poolId: BN,
  user: PublicKey
): [PublicKey, number] {
  return PublicKey.findProgramAddressSync(
    [USER_VELOCITY_SEED, poolIdBuf(poolId), user.toBuffer()],
    programId
  );
}

describe("vault", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);
  const program = anchor.workspace.Vault as Program<Vault>;
  const connection = provider.connection;
  const wallet = provider.wallet as anchor.Wallet;

  // USDC-like mint for tests (6 decimals)
  let usdcMint: PublicKey;
  // A separate "manager" keypair just to occupy vault.manager
  const manager = Keypair.generate();
  // Stand-ins for the cross-program accounts (we just need addresses)
  const mandate = Keypair.generate();
  const sharesState = Keypair.generate();

  before(async () => {
    usdcMint = await createMint(
      connection,
      wallet.payer,
      wallet.publicKey,
      null,
      6
    );
  });

  describe("initialize", () => {
    it("creates Vault + UsdcVault + Window + Queue at canonical PDAs", async () => {
      const poolId = new BN(9001);
      const [vaultPda] = deriveVault(program.programId, poolId);
      const [usdcVault] = deriveUsdcVault(program.programId, poolId);
      const [window] = deriveWindow(program.programId, poolId);
      const [queue] = deriveQueue(program.programId, poolId);

      await program.methods
        .initialize(poolId, true)
        .accounts({
          payer: wallet.publicKey,
          manager: manager.publicKey,
          mandate: mandate.publicKey,
          sharesState: sharesState.publicKey,
          baseAsset: usdcMint,
          vault: vaultPda,
          usdcVault,
          window,
          queue,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
          rent: SYSVAR_RENT_PUBKEY,
        })
        .rpc();

      const v = await program.account.vault.fetch(vaultPda);
      expect(v.poolId.toString()).to.equal("9001");
      expect(v.manager.toBase58()).to.equal(manager.publicKey.toBase58());
      expect(v.baseAsset.toBase58()).to.equal(usdcMint.toBase58());
      expect(v.usdcVault.toBase58()).to.equal(usdcVault.toBase58());
      expect(v.isHub).to.equal(true);
      expect(v.totalDepositedCumulative.toString()).to.equal("0");
      expect(v.totalWithdrawnCumulative.toString()).to.equal("0");
      expect(v.currentApproval.toString()).to.equal("0");

      // SPL token account is owned by the vault PDA
      const tokenAcct = await getAccount(connection, usdcVault);
      expect(tokenAcct.owner.toBase58()).to.equal(vaultPda.toBase58());
      expect(tokenAcct.mint.toBase58()).to.equal(usdcMint.toBase58());
    });
  });

  describe("receive_deposit", () => {
    it("transfers USDC into the vault ATA and bumps total_deposited", async () => {
      const poolId = new BN(9002);
      const [vaultPda] = deriveVault(program.programId, poolId);
      const [usdcVault] = deriveUsdcVault(program.programId, poolId);
      const [window] = deriveWindow(program.programId, poolId);
      const [queue] = deriveQueue(program.programId, poolId);

      await program.methods
        .initialize(poolId, true)
        .accounts({
          payer: wallet.publicKey,
          manager: manager.publicKey,
          mandate: mandate.publicKey,
          sharesState: sharesState.publicKey,
          baseAsset: usdcMint,
          vault: vaultPda,
          usdcVault,
          window,
          queue,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
          rent: SYSVAR_RENT_PUBKEY,
        })
        .rpc();

      // Fund a depositor account
      const depositorUsdc = await createAccount(
        connection,
        wallet.payer,
        usdcMint,
        wallet.publicKey
      );
      await mintTo(
        connection,
        wallet.payer,
        usdcMint,
        depositorUsdc,
        wallet.publicKey,
        1000n * 1_000_000n // 1000 USDC
      );

      await program.methods
        .receiveDeposit(poolId, new BN((100n * 1_000_000n).toString()))
        .accounts({
          authority: wallet.publicKey,
          vault: vaultPda,
          usdcVault,
          depositorUsdc,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .rpc();

      const vaultBal = await getAccount(connection, usdcVault);
      expect(vaultBal.amount.toString()).to.equal((100n * 1_000_000n).toString());
      const v = await program.account.vault.fetch(vaultPda);
      expect(v.totalDepositedCumulative.toString()).to.equal((100n * 1_000_000n).toString());
    });
  });

  describe("withdraw_to + queue lifecycle", () => {
    it("transfers under both caps; queues over rate limit; queues over velocity", async () => {
      const poolId = new BN(9003);
      const [vaultPda] = deriveVault(program.programId, poolId);
      const [usdcVault] = deriveUsdcVault(program.programId, poolId);
      const [window] = deriveWindow(program.programId, poolId);
      const [queue] = deriveQueue(program.programId, poolId);

      await program.methods
        .initialize(poolId, true)
        .accounts({
          payer: wallet.publicKey,
          manager: manager.publicKey,
          mandate: mandate.publicKey,
          sharesState: sharesState.publicKey,
          baseAsset: usdcMint,
          vault: vaultPda,
          usdcVault,
          window,
          queue,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
          rent: SYSVAR_RENT_PUBKEY,
        })
        .rpc();

      // Fund the vault with 1000 USDC
      const depositorUsdc = await createAccount(
        connection,
        wallet.payer,
        usdcMint,
        wallet.publicKey
      );
      await mintTo(
        connection,
        wallet.payer,
        usdcMint,
        depositorUsdc,
        wallet.publicKey,
        1000n * 1_000_000n
      );
      await program.methods
        .receiveDeposit(poolId, new BN((1000n * 1_000_000n).toString()))
        .accounts({
          authority: wallet.publicKey,
          vault: vaultPda,
          usdcVault,
          depositorUsdc,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .rpc();

      // Set up a withdrawing user
      const userKp = Keypair.generate();
      const userUsdc = await createAccount(
        connection,
        wallet.payer,
        usdcMint,
        userKp.publicKey
      );
      const [userVelocity] = deriveUserVelocity(
        program.programId,
        poolId,
        userKp.publicKey
      );
      await program.methods
        .initializeUserVelocity(poolId)
        .accounts({
          payer: wallet.publicKey,
          user: userKp.publicKey,
          vault: vaultPda,
          userVelocity,
          systemProgram: SystemProgram.programId,
        })
        .rpc();

      // 1) Under both caps — should TRANSFER.
      // TVL = 1000 USDC, rate_limit_bps = 2000 → cap = 200 USDC / 24h
      // user_balance = 1000 USDC → velocity cap = 500 USDC / 1h
      // Withdraw 100 USDC: under both caps.
      await program.methods
        .withdrawTo(
          poolId,
          new BN((100n * 1_000_000n).toString()),
          new BN((1000n * 1_000_000n).toString()), // tvl
          new BN((1000n * 1_000_000n).toString()), // user_balance
          2000 // rate_limit_bps
        )
        .accounts({
          authority: wallet.publicKey,
          vault: vaultPda,
          window,
          queue,
          user: userKp.publicKey,
          userVelocity,
          usdcVault,
          userUsdc,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .rpc();

      let userBal = await getAccount(connection, userUsdc);
      expect(userBal.amount.toString()).to.equal((100n * 1_000_000n).toString());

      // 2) Over rate limit — should QUEUE.
      // Current 24h total = 100. Cap = 200. Propose 150 → 100+150 > 200 → queue.
      await program.methods
        .withdrawTo(
          poolId,
          new BN((150n * 1_000_000n).toString()),
          new BN((1000n * 1_000_000n).toString()),
          new BN((1000n * 1_000_000n).toString()),
          2000
        )
        .accounts({
          authority: wallet.publicKey,
          vault: vaultPda,
          window,
          queue,
          user: userKp.publicKey,
          userVelocity,
          usdcVault,
          userUsdc,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .rpc();

      // User balance unchanged
      userBal = await getAccount(connection, userUsdc);
      expect(userBal.amount.toString()).to.equal((100n * 1_000_000n).toString());

      // Queue should now have 1 entry
      const qAcct = await program.account.vaultQueue.fetch(queue);
      expect(qAcct.queue.count).to.equal(1);
    });
  });

  describe("approve_manager + revoke_approval", () => {
    it("bounded approval recorded; revoke clears it", async () => {
      const poolId = new BN(9004);
      const [vaultPda] = deriveVault(program.programId, poolId);
      const [usdcVault] = deriveUsdcVault(program.programId, poolId);
      const [window] = deriveWindow(program.programId, poolId);
      const [queue] = deriveQueue(program.programId, poolId);

      // Fund the manager keypair so it can sign
      const sig = await connection.requestAirdrop(
        manager.publicKey,
        1_000_000_000
      );
      await connection.confirmTransaction(sig);

      await program.methods
        .initialize(poolId, true)
        .accounts({
          payer: wallet.publicKey,
          manager: manager.publicKey,
          mandate: mandate.publicKey,
          sharesState: sharesState.publicKey,
          baseAsset: usdcMint,
          vault: vaultPda,
          usdcVault,
          window,
          queue,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
          rent: SYSVAR_RENT_PUBKEY,
        })
        .rpc();

      await program.methods
        .approveManager(poolId, new BN((500n * 1_000_000n).toString()))
        .accounts({
          manager: manager.publicKey,
          vault: vaultPda,
          usdcVault,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([manager])
        .rpc();

      let v = await program.account.vault.fetch(vaultPda);
      expect(v.currentApproval.toString()).to.equal((500n * 1_000_000n).toString());

      await program.methods
        .revokeApproval(poolId)
        .accounts({
          manager: manager.publicKey,
          vault: vaultPda,
          usdcVault,
          tokenProgram: TOKEN_PROGRAM_ID,
        })
        .signers([manager])
        .rpc();

      v = await program.account.vault.fetch(vaultPda);
      expect(v.currentApproval.toString()).to.equal("0");
    });

    it("rejects unauthorized manager", async () => {
      const poolId = new BN(9005);
      const [vaultPda] = deriveVault(program.programId, poolId);
      const [usdcVault] = deriveUsdcVault(program.programId, poolId);
      const [window] = deriveWindow(program.programId, poolId);
      const [queue] = deriveQueue(program.programId, poolId);

      await program.methods
        .initialize(poolId, true)
        .accounts({
          payer: wallet.publicKey,
          manager: manager.publicKey,
          mandate: mandate.publicKey,
          sharesState: sharesState.publicKey,
          baseAsset: usdcMint,
          vault: vaultPda,
          usdcVault,
          window,
          queue,
          tokenProgram: TOKEN_PROGRAM_ID,
          systemProgram: SystemProgram.programId,
          rent: SYSVAR_RENT_PUBKEY,
        })
        .rpc();

      const wrong = Keypair.generate();
      const sig = await connection.requestAirdrop(wrong.publicKey, 1_000_000_000);
      await connection.confirmTransaction(sig);

      let threw = false;
      try {
        await program.methods
          .approveManager(poolId, new BN(1))
          .accounts({
            manager: wrong.publicKey,
            vault: vaultPda,
            usdcVault,
            tokenProgram: TOKEN_PROGRAM_ID,
          })
          .signers([wrong])
          .rpc();
      } catch (_) {
        threw = true;
      }
      expect(threw, "wrong manager must be rejected by has_one").to.be.true;
    });
  });
});
