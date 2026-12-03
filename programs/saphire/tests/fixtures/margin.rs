//! Trader margin fixtures: a settlement mint and `init_trader_margin` via the real instruction.

use {
    super::TestContext,
    anchor_lang::{
        prelude::Pubkey, solana_program::instruction::Instruction, InstructionData, ToAccountMetas,
    },
    anchor_spl::{
        associated_token::{
            get_associated_token_address_with_program_id, ID as ASSOCIATED_TOKEN_PROGRAM_ID,
        },
        token::ID as TOKEN_PROGRAM_ID,
    },
    litesvm::types::TransactionResult,
    litesvm_token::{
        get_spl_account, spl_token::state::Account as SplTokenAccount,
        CreateAssociatedTokenAccountIdempotent, CreateMint, MintTo,
    },
    solana_keypair::Keypair,
    solana_signer::Signer,
};

pub const USDC_DECIMALS: u8 = 6;

/// Lamports airdropped to each test trader (rent for TraderMargin and its vault, plus fees).
pub const TRADER_AIRDROP: u64 = 1_000_000_000;

/// Creates a 6-decimal mint standing in for USDC, with the payer as mint authority.
pub fn create_test_mint(ctx: &mut TestContext) -> Pubkey {
    CreateMint::new(&mut ctx.svm, &ctx.payer)
        .decimals(USDC_DECIMALS)
        .send()
        .expect("failed to create test mint")
}

pub fn new_funded_trader(ctx: &mut TestContext) -> Keypair {
    let trader = Keypair::new();
    ctx.svm
        .airdrop(&trader.pubkey(), TRADER_AIRDROP)
        .expect("failed to fund trader");
    trader
}

pub struct TraderMarginAddresses {
    pub trader_margin: Pubkey,
    pub margin_vault: Pubkey,
    pub bump: u8,
}

pub fn trader_margin_addresses(
    program_id: &Pubkey,
    market: &Pubkey,
    trader: &Pubkey,
    mint: &Pubkey,
) -> TraderMarginAddresses {
    let (trader_margin, bump) =
        Pubkey::find_program_address(&[b"margin", market.as_ref(), trader.as_ref()], program_id);
    let margin_vault =
        get_associated_token_address_with_program_id(&trader_margin, mint, &TOKEN_PROGRAM_ID);
    TraderMarginAddresses {
        trader_margin,
        margin_vault,
        bump,
    }
}

pub fn init_trader_margin_instruction(
    program_id: Pubkey,
    trader: Pubkey,
    market: Pubkey,
    settlement_mint: Pubkey,
) -> Instruction {
    let addresses = trader_margin_addresses(&program_id, &market, &trader, &settlement_mint);
    Instruction::new_with_bytes(
        program_id,
        &saphire::instruction::InitTraderMargin {}.data(),
        saphire::accounts::InitTraderMargin {
            trader,
            market,
            settlement_mint,
            trader_margin: addresses.trader_margin,
            margin_vault: addresses.margin_vault,
            system_program: anchor_lang::system_program::ID,
            token_program: TOKEN_PROGRAM_ID,
            associated_token_program: ASSOCIATED_TOKEN_PROGRAM_ID,
        }
        .to_account_metas(None),
    )
}

/// Sends `init_trader_margin` signed by `trader`.
#[allow(clippy::result_large_err)]
pub fn init_test_trader_margin(
    ctx: &mut TestContext,
    trader: &Keypair,
    market: Pubkey,
    settlement_mint: Pubkey,
) -> TransactionResult {
    let instruction =
        init_trader_margin_instruction(ctx.program_id, trader.pubkey(), market, settlement_mint);
    ctx.send(&[instruction], &[trader])
}

/// Creates `owner`'s associated token account for `mint` and mints `amount` into it.
pub fn fund_token_account(
    ctx: &mut TestContext,
    mint: &Pubkey,
    owner: &Pubkey,
    amount: u64,
) -> Pubkey {
    let token_account = CreateAssociatedTokenAccountIdempotent::new(&mut ctx.svm, &ctx.payer, mint)
        .owner(owner)
        .send()
        .expect("failed to create token account");
    if amount > 0 {
        MintTo::new(&mut ctx.svm, &ctx.payer, mint, &token_account, amount)
            .send()
            .expect("failed to mint test tokens");
    }
    token_account
}

pub fn token_balance(
    ctx: &TestContext,
    token_account: &Pubkey,
) -> u64 {
    get_spl_account::<SplTokenAccount>(&ctx.svm, token_account)
        .expect("token account not found")
        .amount
}

#[derive(Clone, Copy)]
pub enum MarginTransfer {
    Deposit,
    Withdraw,
}

pub struct DepositWithdrawAccounts {
    pub trader: Pubkey,
    pub trader_margin: Pubkey,
    pub margin_vault: Pubkey,
    pub settlement_mint: Pubkey,
    pub trader_token_account: Pubkey,
}

pub fn deposit_withdraw_instruction(
    program_id: Pubkey,
    direction: MarginTransfer,
    accounts: &DepositWithdrawAccounts,
    amount: u64,
) -> Instruction {
    let data = match direction {
        MarginTransfer::Deposit => saphire::instruction::DepositMargin { amount }.data(),
        MarginTransfer::Withdraw => saphire::instruction::WithdrawMargin { amount }.data(),
    };
    Instruction::new_with_bytes(
        program_id,
        &data,
        saphire::accounts::DepositWithdraw {
            trader: accounts.trader,
            trader_margin: accounts.trader_margin,
            margin_vault: accounts.margin_vault,
            settlement_mint: accounts.settlement_mint,
            trader_token_account: accounts.trader_token_account,
            token_program: TOKEN_PROGRAM_ID,
        }
        .to_account_metas(None),
    )
}

/// A trader with an initialised TraderMargin and a funded wallet token account.
pub struct MarginSetup {
    pub trader: Keypair,
    pub market: Pubkey,
    pub mint: Pubkey,
    pub trader_margin: Pubkey,
    pub margin_vault: Pubkey,
    pub trader_token_account: Pubkey,
}

impl MarginSetup {
    pub fn accounts(&self) -> DepositWithdrawAccounts {
        DepositWithdrawAccounts {
            trader: self.trader.pubkey(),
            trader_margin: self.trader_margin,
            margin_vault: self.margin_vault,
            settlement_mint: self.mint,
            trader_token_account: self.trader_token_account,
        }
    }
}

// TODO(#9): take a real Market (and admit the trader) once Segment A lands create_market / admit_trader.
pub fn setup_test_margin(
    ctx: &mut TestContext,
    mint: Pubkey,
    wallet_tokens: u64,
) -> MarginSetup {
    let trader = new_funded_trader(ctx);
    let market = Pubkey::new_unique();
    init_test_trader_margin(ctx, &trader, market, mint).expect("init_trader_margin failed");
    let addresses = trader_margin_addresses(&ctx.program_id, &market, &trader.pubkey(), &mint);
    let trader_token_account = fund_token_account(ctx, &mint, &trader.pubkey(), wallet_tokens);
    MarginSetup {
        trader,
        market,
        mint,
        trader_margin: addresses.trader_margin,
        margin_vault: addresses.margin_vault,
        trader_token_account,
    }
}

/// Sends a deposit or withdraw signed by `signer`, on a fresh blockhash so repeats are not deduplicated.
#[allow(clippy::result_large_err)]
pub fn send_margin_transfer(
    ctx: &mut TestContext,
    signer: &Keypair,
    direction: MarginTransfer,
    accounts: &DepositWithdrawAccounts,
    amount: u64,
) -> TransactionResult {
    ctx.svm.expire_blockhash();
    let instruction = deposit_withdraw_instruction(ctx.program_id, direction, accounts, amount);
    ctx.send(&[instruction], &[signer])
}

#[allow(clippy::result_large_err)]
pub fn deposit_test_margin(
    ctx: &mut TestContext,
    setup: &MarginSetup,
    amount: u64,
) -> TransactionResult {
    send_margin_transfer(
        ctx,
        &setup.trader,
        MarginTransfer::Deposit,
        &setup.accounts(),
        amount,
    )
}

#[allow(clippy::result_large_err)]
pub fn withdraw_test_margin(
    ctx: &mut TestContext,
    setup: &MarginSetup,
    amount: u64,
) -> TransactionResult {
    send_margin_transfer(
        ctx,
        &setup.trader,
        MarginTransfer::Withdraw,
        &setup.accounts(),
        amount,
    )
}

/// Asserts the transaction failed and its logs mention `expected` (an error name or message).
pub fn assert_fails_with(
    result: TransactionResult,
    expected: &str,
) {
    let err = result.expect_err("transaction should fail");
    assert!(
        err.meta.logs.iter().any(|log| log.contains(expected)),
        "expected '{expected}'\nerror: {:?}\nlogs: {:#?}",
        err.err,
        err.meta.logs,
    );
}
