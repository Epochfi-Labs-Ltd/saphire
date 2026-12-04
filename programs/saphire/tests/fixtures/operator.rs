//! Operator fixtures: register and deactive operator via the real instruction.

use {
    super::TestContext,
    crate::fixtures::install_anchor_account,
    anchor_lang::{
        prelude::Pubkey, solana_program::instruction::Instruction, InstructionData, Space,
        ToAccountMetas,
    },
    saphire::state::{Config, OperatorData},
};

pub const CONFIG_SPACE: usize = 8 + Config::INIT_SPACE;
pub const OPERATOR_SPACE: usize = 8 + OperatorData::INIT_SPACE;

pub fn register_operator_instruction(
    ctx: &TestContext,
    admin: &Pubkey,
    operator: &Pubkey,
    config: &Pubkey,
    operator_pda: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        ctx.program_id,
        &saphire::instruction::RegisterOperator {}.data(),
        saphire::accounts::RegisterOperator {
            admin: *admin,
            operator: *operator,
            config: *config,
            operator_pda: *operator_pda,
            system_program: anchor_lang::system_program::ID,
        }
        .to_account_metas(None),
    )
}

pub fn create_config(
    ctx: &mut TestContext,
    authority: Pubkey,
) -> Pubkey {
    let (config_pda, config_bump) = Pubkey::find_program_address(&[b"config"], &ctx.program_id);

    let config: Config = Config {
        authority,
        protocol_fee_bps: 100,
        fee_vault: Pubkey::new_unique(),
        rate_ceiling: 1_000_000,
        paused: false,
        bump: config_bump,
    };

    install_anchor_account(ctx, config_pda, &config, CONFIG_SPACE);

    config_pda
}

pub fn operator_pda(
    program_id: &Pubkey,
    operator: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[b"operator", operator.as_ref()], program_id)
}

pub fn assert_error(
    _err: &impl std::fmt::Debug,
    logs: &[String],
    expected: &str,
) {
    let logs = logs.join("\n");

    assert!(
        logs.contains(expected),
        "Expected error '{}', but received:\n{}",
        expected,
        logs
    );
}

pub fn deactivate_operator_instruction(
    ctx: &TestContext,
    admin: &Pubkey,
    operator: &Pubkey,
    operator_pda: &Pubkey,
    config: &Pubkey,
) -> Instruction {
    Instruction::new_with_bytes(
        ctx.program_id,
        &saphire::instruction::DeactivateOperator {}.data(),
        saphire::accounts::DeactivateOperator {
            admin: *admin,
            operator: *operator,
            operator_pda: *operator_pda,
            config: *config,
        }
        .to_account_metas(None),
    )
}
