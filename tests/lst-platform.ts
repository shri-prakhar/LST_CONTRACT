import * as anchor from "@coral-xyz/anchor";
import { Program } from "@coral-xyz/anchor";
import { LstPlatform } from "../target/types/lst_platform";
import { Keypair, LAMPORTS_PER_SOL, PublicKey } from "@solana/web3.js";
import * as splToken from "@solana/spl-token";
import { assert, expect } from "chai";
import { TOKEN_PROGRAM_ID } from "@coral-xyz/anchor/dist/cjs/utils/token";

describe("lst-platform", () => {
  const provider = anchor.AnchorProvider.env();
  anchor.setProvider(provider);

  const program = anchor.workspace.lstPlatform as Program<LstPlatform>;

  const admin = provider.wallet;
  const user = anchor.web3.Keypair.generate();
  const mintKeypait = anchor.web3.Keypair.generate();
  let psolMint_key : PublicKey = mintKeypait.publicKey;

  let userAta;PublicKey;

  let globalState : PublicKey;
  let vaultState :  PublicKey;
  let userState : PublicKey;
  let bumpGlobal: number;
  let bumpVault: number;
  let bumpUser : number;
  let stakeListener: number | null = null;
  let yieldListener: number | null = null;
  let unstakeReqListener: number | null = null;
  let claimListener: number | null = null;

  after(async () => {
    if (stakeListener !== null) { await program.removeEventListener(stakeListener)};
    if (yieldListener !== null) { await program.removeEventListener(yieldListener)};
    if (unstakeReqListener !== null) { await program.removeEventListener(unstakeReqListener)};
    if (claimListener !== null) { await program.removeEventListener(claimListener)};
  })
  

  it("Set up test enviornment" ,  async () => {
    [globalState , bumpGlobal] = await PublicKey.findProgramAddressSync([Buffer.from("globalState")],program.programId);
    [vaultState , bumpVault] = await PublicKey.findProgramAddressSync([Buffer.from("vault")] , program.programId);
    [userState , bumpUser] = await PublicKey.findProgramAddressSync([Buffer.from("user") , user.publicKey.toBuffer()] , program.programId);

    const transaction = await provider.connection.requestAirdrop(user.publicKey , 5 * LAMPORTS_PER_SOL);
    await provider.connection.confirmTransaction(transaction , "confirmed");
    const accountInfo = await provider.connection.getAccountInfo(user.publicKey)
    console.log(globalState , vaultState , userState , user.publicKey , admin.publicKey , psolMint_key)
    assert.ok(accountInfo.lamports == 5 * LAMPORTS_PER_SOL)
  })


  it("initialize global state", async () => {
    await provider.connection.getLatestBlockhashAndContext("confirmed");

    const tx = await program.methods.initialiseglobalstate(new anchor.BN(2)).accounts({
      admin:admin.publicKey,
      psolMint:psolMint_key,
      tokenProgram:TOKEN_PROGRAM_ID,
    })
    .signers([mintKeypait])
    .rpc();
    console.log("Your transaction signature", tx);
    const state = await program.account.globalState.fetch(globalState);
    expect(state.admin.toBase58()).to.equal(admin.publicKey.toBase58());
    expect(state.totalStakedSol.toNumber()).to.equal(0);
    expect(state.totalPsolSupply.toNumber()).to.equal(0);
    expect(state.exchangeRate.toNumber()).to.equal(1_000_000_000);
    expect(state.cooldownPeriod.toNumber()).to.equal(2);

    const mint_info = await splToken.getMint(provider.connection , psolMint_key );
    expect(mint_info.decimals).to.equal(9)
    userAta = await splToken.getAssociatedTokenAddress(psolMint_key , user.publicKey);
    await splToken.createAssociatedTokenAccount(
      provider.connection,
      admin.payer,
      psolMint_key,
      user.publicKey
    )
    const ataInfo = await provider.connection.getAccountInfo(userAta);
    console.log(ataInfo)

  });
  it("stake SOL: user stakes 0.6 SOL" , async () => {
      await provider.connection.getLatestBlockhashAndContext("confirmed");
      stakeListener = program.addEventListener("stakeEvent" , (event , slot) =>{
        console.log("StakeEvent: " , event , "slot: " , slot);
      });
      await provider.connection.getLatestBlockhashAndContext("confirmed");
      await program.methods.stakesol(new anchor.BN(0.6 * LAMPORTS_PER_SOL)).accounts({
        user:user.publicKey,
        psolMinted:psolMint_key,
        userPsolAccount:userAta,
        tokenProgram:TOKEN_PROGRAM_ID,
      })
      .signers([user])
      .rpc({commitment:"confirmed"});
      await provider.connection.getLatestBlockhashAndContext("confirmed");
      const state = await program.account.globalState.fetch(globalState);
      const userStake = await program.account.userState.fetch(userState);

      expect(state.totalStakedSol.toNumber()).to.be.greaterThan(0);
      expect(state.totalPsolSupply.toNumber() ).to.be.greaterThan(0);
      expect(userStake.owner.toBase58()).to.equal(user.publicKey.toBase58());
      expect(userStake.stakedSol.toNumber()).to.be.greaterThan(0);
  });
  it("update yield: admin adds rewards"  , async () => {
    await provider.connection.getLatestBlockhashAndContext("confirmed");
    yieldListener = await program.addEventListener("yieldUpdateEvent" , (event , slot) => {
      console.log("YieldUpdateEvent: " , event , "slot : " , slot)
    });
    await provider.connection.getLatestBlockhashAndContext("confirmed");
    await program.methods.updateyield(new anchor.BN(0.08 * LAMPORTS_PER_SOL)).accounts({
      admin:admin.publicKey,
    }).rpc({commitment:"confirmed"});

    const stateAfter = await program.account.globalState.fetch(globalState);
    expect(stateAfter.exchangeRate.toNumber()).to.be.greaterThan(1_000_000_000);
    expect(stateAfter.totalStakedSol.toNumber()).to.be.greaterThan(0);
  });

  it("request unstake: user requests to unstake " , async () => {
    await provider.connection.getLatestBlockhashAndContext("confirmed");
    unstakeReqListener = await program.addEventListener("unstakeRequestedevent" , (event , slot ) => {
      console.log(" UnstakeRequestedevent: " , event , "slot: " , slot)
    });

  const tokenAccount = await splToken.getAccount(provider.connection , userAta);
  const psolBalance = await Number(tokenAccount.amount);
  expect(psolBalance).to.be.greaterThan(0);
    await provider.connection.getLatestBlockhashAndContext("confirmed");
  await program.methods.requestunstake(new anchor.BN(psolBalance/2)).accounts({
    user:user.publicKey,
  })
  .signers([user])
  .rpc({commitment:"confirmed"});

  const userStake = await program.account.userState.fetch(userState);
  expect(userStake.pendingUnstake.toNumber()).to.equal(psolBalance/2);
  expect(userStake.cooldownStart.toNumber() ).to.greaterThan(0);
  });
  it("claim unstake: after cooldown user claims SOL back" , async () => {
    await provider.connection.getLatestBlockhashAndContext("confirmed");
    claimListener = await program.addEventListener("claimUnstakedEvent" , (event , slot) => {
      console.log("ClaimUnstakedEvent: " , event , "slot: " , slot);
    });

    console.log("waiting for cooldown...");
    await new Promise((r) => setTimeout(r, 3000));

    const beforeBal = await provider.connection.getBalance(user.publicKey);

    await program.methods.claimunstake().accounts({
      user:user.publicKey,
      psolMint:psolMint_key,
      userPsolAccount:userAta,
      tokenProgram:TOKEN_PROGRAM_ID,
    })
    .signers([user])
    .rpc({commitment:"confirmed"});

    const afterBal = await provider.connection.getBalance(user.publicKey);
    expect(afterBal).to.be.greaterThan(beforeBal);

    const userStake = await program.account.userState.fetch(userState);
    expect(userStake.pendingUnstake.toNumber()).to.equal(0);
    expect(userStake.cooldownStart.toNumber()).to.equal(0);
  })
});
