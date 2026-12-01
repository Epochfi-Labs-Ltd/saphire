use {
    crate::fixtures::{install_anchor_account, TestContext},
    anchor_lang::{
        prelude::Pubkey,
        solana_program::instruction::Instruction,
        Discriminator,
        InstructionData,
        Space,
        ToAccountMetas,
    },
    saphire::state::Config,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

const INITIAL_PROTOCOL_FEE_BPS: u16 = 10;
const INITIAL_RATE_CEILING: u64 = 1_000_000;
const INITIAL_PAUSED: bool = false;

struct UpdateConfigTestContext {
    ctx: TestContext,
    admin: Keypair,
    unauthorized_user: Keypair,
    config: Pubkey,
}

impl UpdateConfigTestContext {
    fn new() -> Self {
        let mut ctx = TestContext::new();

        let admin = Keypair::new();
        let unauthorized_user = Keypair::new();

        let (config_address, config_bump) =
            Pubkey::find_program_address(
                &[b"config"],
                &ctx.program_id,
            );

        let config_state = Config {
            authority: admin.pubkey(),
            protocol_fee_bps: INITIAL_PROTOCOL_FEE_BPS,
            fee_vault: Pubkey::new_unique(),
            rate_ceiling: INITIAL_RATE_CEILING,
            paused: INITIAL_PAUSED,
            bump: config_bump,
        };

        let space =
            Config::DISCRIMINATOR.len() + Config::INIT_SPACE;

        install_anchor_account(
            &mut ctx,
            config_address,
            &config_state,
            space,
        );

        Self {
            ctx,
            admin,
            unauthorized_user,
            config: config_address,
        }
    }

    fn update_config_ix(
        &self,
        admin: Pubkey,
        config: Pubkey,
        protocol_fee_bps: Option<u16>,
        rate_ceiling: Option<u64>,
        paused: Option<bool>,
    ) -> Instruction {
        Instruction::new_with_bytes(
            self.ctx.program_id,
            &saphire::instruction::UpdateConfig {
                protocol_fee_bps,
                rate_ceiling,
                paused,
            }
            .data(),
            saphire::accounts::UpdateConfig {
                admin,
                config,
            }
            .to_account_metas(None),
        )
    }

    fn update_config(
        &mut self,
        protocol_fee_bps: Option<u16>,
        rate_ceiling: Option<u64>,
        paused: Option<bool>,
    ) -> litesvm::types::TransactionResult {
        let ix = self.update_config_ix(
            self.admin.pubkey(),
            self.config,
            protocol_fee_bps,
            rate_ceiling,
            paused,
        );

        self.ctx.send(&[ix], &[&self.admin])
    }

    
    fn fetch_config(&self) -> Config {
        self.ctx.fetch(&self.config)
    }
}


fn assert_error_contains(
    result: litesvm::types::TransactionResult,
    expected: &str,
) {
    let err = result.expect_err("transaction should fail");

    assert!(
        err.meta.logs.iter().any(|log| log.contains(expected)),
        "expected error containing '{expected}'\nerror: {:?}\nlogs: {:#?}",
        err.err,
        err.meta.logs,
    );
}


#[test]
fn update_config_updates_all_fields() {
    let mut test = UpdateConfigTestContext::new();

    let new_protocol_fee_bps = 50;
    let new_rate_ceiling = 2_000_000;
    let new_paused = true;

    let result = test.update_config(
        Some(new_protocol_fee_bps),
        Some(new_rate_ceiling),
        Some(new_paused),
    );

    assert!(
        result.is_ok(),
        "update_config failed: {result:?}",
    );

    let config = test.fetch_config();

    assert_eq!(
        config.protocol_fee_bps,
        new_protocol_fee_bps,
    );

    assert_eq!(
        config.rate_ceiling,
        new_rate_ceiling,
    );

    assert_eq!(config.paused, new_paused);

    assert_eq!(config.authority, test.admin.pubkey());
}

#[test]
fn update_config_updates_only_protocol_fee() {
    let mut test = UpdateConfigTestContext::new();

    let new_protocol_fee_bps = 100;

    let result = test.update_config(
        Some(new_protocol_fee_bps),
        None,
        None,
    );

    assert!(
        result.is_ok(),
        "update_config failed: {result:?}",
    );

    let config = test.fetch_config();

    assert_eq!(
        config.protocol_fee_bps,
        new_protocol_fee_bps,
    );

    assert_eq!(
        config.rate_ceiling,
        INITIAL_RATE_CEILING,
    );

    assert_eq!(config.paused, INITIAL_PAUSED);
}

#[test]
fn update_config_updates_only_rate_ceiling() {
    let mut test = UpdateConfigTestContext::new();

    let new_rate_ceiling = 5_000_000;

    let result = test.update_config(
        None,
        Some(new_rate_ceiling),
        None,
    );

    assert!(
        result.is_ok(),
        "update_config failed: {result:?}",
    );

    let config = test.fetch_config();

    assert_eq!(
        config.rate_ceiling,
        new_rate_ceiling,
    );

    assert_eq!(
        config.protocol_fee_bps,
        INITIAL_PROTOCOL_FEE_BPS,
    );

    assert_eq!(config.paused, INITIAL_PAUSED);
}

#[test]
fn update_config_updates_only_paused_status() {
    let mut test = UpdateConfigTestContext::new();

    let result = test.update_config(
        None,
        None,
        Some(true),
    );

    assert!(
        result.is_ok(),
        "update_config failed: {result:?}",
    );

    let config = test.fetch_config();

    assert!(config.paused);

    assert_eq!(
        config.protocol_fee_bps,
        INITIAL_PROTOCOL_FEE_BPS,
    );

    assert_eq!(
        config.rate_ceiling,
        INITIAL_RATE_CEILING,
    );
}

#[test]
fn update_config_can_unpause_protocol() {
    let mut test = UpdateConfigTestContext::new();

    let pause_result = test.update_config(
        None,
        None,
        Some(true),
    );

    assert!(
        pause_result.is_ok(),
        "failed to pause protocol: {pause_result:?}",
    );

    assert!(test.fetch_config().paused);

    let unpause_result = test.update_config(
        None,
        None,
        Some(false),
    );

    assert!(
        unpause_result.is_ok(),
        "failed to unpause protocol: {unpause_result:?}",
    );

    assert!(!test.fetch_config().paused);
}

#[test]
fn update_config_with_all_none_preserves_state() {
    let mut test = UpdateConfigTestContext::new();

    let original_config = test.fetch_config();

    let result = test.update_config(
        None,
        None,
        None,
    );

    assert!(
        result.is_ok(),
        "update_config with None values failed: {result:?}",
    );

    let updated_config = test.fetch_config();

    assert_eq!(
        updated_config.protocol_fee_bps,
        original_config.protocol_fee_bps,
    );

    assert_eq!(
        updated_config.rate_ceiling,
        original_config.rate_ceiling,
    );

    assert_eq!(
        updated_config.paused,
        original_config.paused,
    );

    assert_eq!(
        updated_config.authority,
        original_config.authority,
    );

    assert_eq!(
        updated_config.fee_vault,
        original_config.fee_vault,
    );
}

#[test]
fn update_config_rejects_unauthorized_user() {
    let mut test = UpdateConfigTestContext::new();

    let ix = test.update_config_ix(
        test.unauthorized_user.pubkey(),
        test.config,
        Some(100),
        Some(2_000_000),
        Some(true),
    );

    let result = test.ctx.send(
        &[ix],
        &[&test.unauthorized_user],
    );

    assert_error_contains(
        result,
        "UnauthorizedAccess",
    );

    let config = test.fetch_config();

    assert_eq!(
        config.protocol_fee_bps,
        INITIAL_PROTOCOL_FEE_BPS,
    );

    assert_eq!(
        config.rate_ceiling,
        INITIAL_RATE_CEILING,
    );

    assert_eq!(config.paused, INITIAL_PAUSED);
}

#[test]
fn update_config_rejects_zero_protocol_fee() {
    let mut test = UpdateConfigTestContext::new();

    let result = test.update_config(
        Some(0),
        None,
        None,
    );

    assert_error_contains(
        result,
        "InvalidParams",
    );

    let config = test.fetch_config();

    assert_eq!(
        config.protocol_fee_bps,
        INITIAL_PROTOCOL_FEE_BPS,
    );
}

#[test]
fn update_config_rejects_protocol_fee_above_10000() {
    let mut test = UpdateConfigTestContext::new();

    let result = test.update_config(
        Some(10_001),
        None,
        None,
    );

    assert_error_contains(
        result,
        "InvalidParams",
    );

    let config = test.fetch_config();

    assert_eq!(
        config.protocol_fee_bps,
        INITIAL_PROTOCOL_FEE_BPS,
    );
}

#[test]
fn update_config_accepts_maximum_protocol_fee() {
    let mut test = UpdateConfigTestContext::new();

    let result = test.update_config(
        Some(10_000),
        None,
        None,
    );

    assert!(
        result.is_ok(),
        "10,000 bps should be accepted: {result:?}",
    );

    let config = test.fetch_config();

    assert_eq!(config.protocol_fee_bps, 10_000);
}

#[test]
fn update_config_rejects_zero_rate_ceiling() {
    let mut test = UpdateConfigTestContext::new();

    let result = test.update_config(
        None,
        Some(0),
        None,
    );

    assert_error_contains(
        result,
        "InvalidParams",
    );

    let config = test.fetch_config();

    assert_eq!(
        config.rate_ceiling,
        INITIAL_RATE_CEILING,
    );
}

#[test]
fn update_config_rejects_wrong_config_pda() {
    let mut test = UpdateConfigTestContext::new();

    let wrong_config = Pubkey::new_unique();

    let (_, config_bump) = Pubkey::find_program_address(
        &[b"config"],
        &test.ctx.program_id,
    );

    let fake_config = Config {
        authority: test.admin.pubkey(),
        protocol_fee_bps: INITIAL_PROTOCOL_FEE_BPS,
        fee_vault: Pubkey::new_unique(),
        rate_ceiling: INITIAL_RATE_CEILING,
        paused: INITIAL_PAUSED,
        bump: config_bump,
    };

    let space =
        Config::DISCRIMINATOR.len() + Config::INIT_SPACE;

    install_anchor_account(
        &mut test.ctx,
        wrong_config,
        &fake_config,
        space,
    );

    let ix = test.update_config_ix(
        test.admin.pubkey(),
        wrong_config,
        Some(100),
        None,
        None,
    );

    let result = test.ctx.send(
        &[ix],
        &[&test.admin],
    );

    let err = result.expect_err(
        "wrong config PDA should be rejected",
    );

    assert!(
        err.meta.logs.iter().any(|log| {
            log.contains("seeds constraint")
                || log.contains("ConstraintSeeds")
        }),
        "expected PDA constraint failure: {:?}\nlogs: {:#?}",
        err.err,
        err.meta.logs,
    );

    let config = test.fetch_config();

    assert_eq!(
        config.protocol_fee_bps,
        INITIAL_PROTOCOL_FEE_BPS,
    );
}
