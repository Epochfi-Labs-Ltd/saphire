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
    litesvm_token::CreateMint,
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
