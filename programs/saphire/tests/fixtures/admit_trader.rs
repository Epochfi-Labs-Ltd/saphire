
use super::TestContext;

use anchor_lang::{
    solana_program::instruction::Instruction,
    InstructionData,
    ToAccountMetas,
};
use anchor_lang::prelude::Pubkey;

/// Derives the eligibility PDA for a trader in a specific market.
pub fn eligibility_pda(
    program_id: &Pubkey,
    market: &Pubkey,
    trader: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            b"eligible",
            market.as_ref(),
            trader.as_ref(),
        ],
        program_id,
    )
}

/// Builds the admit_trader instruction.
pub fn admit_trader_instruction(
    ctx: &TestContext,
    operator: &Pubkey,
    operator_pda: &Pubkey,
    trader: &Pubkey,
    settlement_mint: &Pubkey,
    market: &Pubkey,
    eligibility: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        ctx.program_id,
        &saphire::instruction::AdmitTrader {}.data(),
        saphire::accounts::AdmitTrader {
            operator: *operator,
            operator_pda: *operator_pda,
            trader: *trader,
            settlement_mint: *settlement_mint,
            market: *market,
            eligibility: *eligibility,
            system_program: anchor_lang::system_program::ID,
        }
        .to_account_metas(None),
    )
}
