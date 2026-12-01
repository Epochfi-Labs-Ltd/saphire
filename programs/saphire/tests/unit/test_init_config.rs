use {
    crate::fixtures::TestContext,
    anchor_lang::{
        prelude::Pubkey, solana_program::instruction::Instruction, InstructionData, ToAccountMetas,
    },
    anchor_spl::{
        associated_token::{
            get_associated_token_address_with_program_id, ID as ASSOCIATED_TOKEN_PROGRAM_ID,
        },
        token::ID as TOKEN_PROGRAM_ID,
    },
    litesvm_token::{
        spl_token::state::Account as SplTokenAccount, CreateAssociatedTokenAccount, CreateMint,
    },
    saphire::state::Config,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

const USDC_DECIMALS: u8 = 6;
const DEFAULT_PROTOCOL_FEE_BPS: u16 = 10;
const DEFAULT_RATE_CEILING: u64 = 1_000_000;

struct InitConfigTestContext {
    ctx: TestContext,
    admin: Keypair,
    mint: Pubkey,
    config: Pubkey,
    fee_vault: Pubkey,
}

impl InitConfigTestContext {
    fn new() -> Self {
        let mut ctx = TestContext::new();

        let admin = Keypair::new();

        ctx.svm
            .airdrop(&admin.pubkey(), 10_000_000_000)
            .expect("failed to fund admin");

        let mint_authority = ctx.payer.pubkey();

        let mint = CreateMint::new(&mut ctx.svm, &ctx.payer)
            .authority(&mint_authority)
            .decimals(USDC_DECIMALS)
            .send()
            .expect("failed to create test USDC mint");

        let dummy_owner = Pubkey::new_unique();

        CreateAssociatedTokenAccount::new(&mut ctx.svm, &ctx.payer, &mint)
            .owner(&dummy_owner)
            .send()
            .expect("failed to initialize associated token program");

        let (config, _) = Pubkey::find_program_address(&[b"config"], &ctx.program_id);

        let fee_vault =
            get_associated_token_address_with_program_id(&config, &mint, &TOKEN_PROGRAM_ID);

        Self {
            ctx,
            admin,
            mint,
            config,
            fee_vault,
        }
    }

    fn initialize_ix(
        &self,
        config: Pubkey,
        fee_vault: Pubkey,
        mint: Pubkey,
        protocol_fee_bps: u16,
        rate_ceiling: u64,
    ) -> Instruction {
        Instruction::new_with_bytes(
            self.ctx.program_id,
            &saphire::instruction::InitConfig {
                protocol_fee_bps,
                rate_ceiling,
            }
            .data(),
            saphire::accounts::InitConfig {
                admin: self.admin.pubkey(),
                config,
                mint_address: mint,
                fee_vault,
                system_program: anchor_lang::system_program::ID,
                token_program: TOKEN_PROGRAM_ID,
                associated_token_program: ASSOCIATED_TOKEN_PROGRAM_ID,
            }
            .to_account_metas(None),
        )
    }

    fn initialize(
        &mut self,
        protocol_fee_bps: u16,
        rate_ceiling: u64,
    ) -> litesvm::types::TransactionResult {
        let ix = self.initialize_ix(
            self.config,
            self.fee_vault,
            self.mint,
            protocol_fee_bps,
            rate_ceiling,
        );
        self.ctx.send(&[ix], &[&self.admin])
    }
}

fn assert_invalid_params(result: litesvm::types::TransactionResult) {
    let err = result.expect_err("instruction should fail");

    assert!(
        err.meta
            .logs
            .iter()
            .any(|log| { log.contains("InvalidParams") }),
        "expected InvalidParams, got: {:?}\nlogs: {:#?}",
        err.err,
        err.meta.logs,
    );
}

#[test]
fn init_config_success() {
    let mut test = InitConfigTestContext::new();

    let result = test.initialize(DEFAULT_PROTOCOL_FEE_BPS, DEFAULT_RATE_CEILING);

    assert!(result.is_ok(), "init_config failed: {result:?}",);

    let account = test
        .ctx
        .svm
        .get_account(&test.config)
        .expect("config account was not created");

    assert_eq!(account.owner, test.ctx.program_id);

    let config: Config = test.ctx.fetch(&test.config);

    assert_eq!(config.authority, test.admin.pubkey());
    assert_eq!(config.protocol_fee_bps, DEFAULT_PROTOCOL_FEE_BPS);
    assert_eq!(config.rate_ceiling, DEFAULT_RATE_CEILING);
    assert_eq!(config.fee_vault, test.fee_vault);
    assert!(!config.paused);

    let (_, expected_bump) = Pubkey::find_program_address(&[b"config"], &test.ctx.program_id);

    assert_eq!(config.bump, expected_bump);

    let fee_vault_account = test
        .ctx
        .svm
        .get_account(&test.fee_vault)
        .expect("fee vault ATA was not created");

    assert_eq!(fee_vault_account.owner, TOKEN_PROGRAM_ID);

    let token_account =
        <SplTokenAccount as anchor_lang::solana_program::program_pack::Pack>::unpack(
            &fee_vault_account.data,
        )
        .expect("failed to deserialize fee vault");

    assert_eq!(token_account.mint, test.mint);
    assert_eq!(token_account.owner, test.config);
    assert_eq!(token_account.amount, 0);
}

#[test]
fn init_config_rejects_zero_protocol_fee() {
    let mut test = InitConfigTestContext::new();

    let result = test.initialize(0, DEFAULT_RATE_CEILING);

    assert_invalid_params(result);

    assert!(
        test.ctx.svm.get_account(&test.config).is_none(),
        "config should not exist after failed initialization",
    );
}

#[test]
fn init_config_rejects_protocol_fee_above_10000() {
    let mut test = InitConfigTestContext::new();

    let result = test.initialize(10_001, DEFAULT_RATE_CEILING);

    assert_invalid_params(result);

    assert!(
        test.ctx.svm.get_account(&test.config).is_none(),
        "config should not exist after failed initialization",
    );
}

#[test]
fn init_config_accepts_maximum_protocol_fee() {
    let mut test = InitConfigTestContext::new();

    let result = test.initialize(10_000, DEFAULT_RATE_CEILING);

    assert!(result.is_ok(), "10,000 bps should be accepted: {result:?}",);

    let config: Config = test.ctx.fetch(&test.config);

    assert_eq!(config.protocol_fee_bps, 10_000);
}

#[test]
fn init_config_rejects_zero_rate_ceiling() {
    let mut test = InitConfigTestContext::new();

    let result = test.initialize(DEFAULT_PROTOCOL_FEE_BPS, 0);

    assert_invalid_params(result);

    assert!(
        test.ctx.svm.get_account(&test.config).is_none(),
        "config should not exist after failed initialization",
    );
}

#[test]
fn init_config_rejects_existing_config() {
    let mut test = InitConfigTestContext::new();

    let first_result = test.initialize(DEFAULT_PROTOCOL_FEE_BPS, DEFAULT_RATE_CEILING);

    assert!(
        first_result.is_ok(),
        "first initialization failed: {first_result:?}",
    );

    let second_result = test.initialize(100, 2_000_000);

    let err = second_result.expect_err("second initialization should fail");

    assert!(
        err.meta
            .logs
            .iter()
            .any(|log| { log.contains("already in use") || log.contains("already initialized") }),
        "unexpected error: {:?}\nlogs: {:#?}",
        err.err,
        err.meta.logs,
    );

    let config: Config = test.ctx.fetch(&test.config);

    assert_eq!(config.protocol_fee_bps, DEFAULT_PROTOCOL_FEE_BPS,);

    assert_eq!(config.rate_ceiling, DEFAULT_RATE_CEILING,);
}

#[test]
fn init_config_rejects_wrong_config_pda() {
    let mut test = InitConfigTestContext::new();

    let wrong_config = Pubkey::new_unique();

    let wrong_fee_vault =
        get_associated_token_address_with_program_id(&wrong_config, &test.mint, &TOKEN_PROGRAM_ID);

    let ix = test.initialize_ix(
        wrong_config,
        wrong_fee_vault,
        test.mint,
        DEFAULT_PROTOCOL_FEE_BPS,
        DEFAULT_RATE_CEILING,
    );

    let result = test.ctx.send(&[ix], &[&test.admin]);

    let err = result.expect_err("wrong config PDA should be rejected");

    assert!(
        err.meta
            .logs
            .iter()
            .any(|log| { log.contains("seeds constraint") || log.contains("ConstraintSeeds") }),
        "expected PDA constraint failure: {:?}\nlogs: {:#?}",
        err.err,
        err.meta.logs,
    );
}
