use saphire::state::Reserve;
use {
    super::{
        create_config, create_market_instruction, fund_token_account, market_addresses,
        operator_pda, register_operator_instruction, CreateMarketParams, TestContext,
    },
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{program_option::COption, program_pack::Pack},
        AccountSerialize, InstructionData, ToAccountMetas,
    },
    anchor_spl::token::ID as TOKEN_PROGRAM_ID,
    litesvm_token::spl_token::state::Mint as SplMint,
    solana_account::Account,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

pub const EXPECTED_MINT: Pubkey =
    Pubkey::from_str_const("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v");

pub const FUNDING_AIRDROP: u64 = 5_000_000_000;

/// Installs a valid classic SPL Token mint at the hardcoded EXPECTED_MINT address.
/// The payer is the mint authority, allowing fund_token_account() to mint test tokens.
pub fn install_expected_usdc_mint(ctx: &mut TestContext) {
    let mint = SplMint {
        mint_authority: COption::Some(ctx.payer.pubkey()),
        supply: 0,
        decimals: 6,
        is_initialized: true,
        freeze_authority: COption::None,
    };

    let mut data = vec![0u8; SplMint::LEN];
    SplMint::pack(mint, &mut data).expect("failed to pack test USDC mint");

    ctx.svm
        .set_account(
            EXPECTED_MINT,
            Account {
                lamports: 1_000_000_000,
                data,
                owner: TOKEN_PROGRAM_ID,
                executable: false,
                rent_epoch: 0,
            },
        )
        .expect("failed to install test USDC mint");
}

pub struct ReserveSetup {
    pub operator: Keypair,
    pub admin: Keypair,
    pub mint: Pubkey,
    pub market: Pubkey,
    pub reserve: Pubkey,
    pub reserve_vault: Pubkey,
    pub operator_ata: Pubkey,
    pub operator_pda: Pubkey,
    pub config: Pubkey,
}

pub struct ReserveInstructionArgs {
    pub program_id: Pubkey,
    pub operator: Pubkey,
    pub operator_pda: Pubkey,
    pub market: Pubkey,
    pub reserve: Pubkey,
    pub settlement_mint: Pubkey,
    pub reserve_vault: Pubkey,
    pub operator_ata: Pubkey,
    pub amount: u64,
}

pub fn fund_reserve_instruction(
    params: ReserveInstructionArgs
) -> anchor_lang::solana_program::instruction::Instruction {
    anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
        params.program_id,
        &saphire::instruction::FundReserve {
            amount: params.amount,
        }
        .data(),
        saphire::accounts::FundReserve {
            operator: params.operator,
            operator_pda: params.operator_pda,
            market: params.market,
            reserve: params.reserve,
            settlement_mint: params.settlement_mint,
            reserve_vault: params.reserve_vault,
            operator_ata: params.operator_ata,
            token_program: TOKEN_PROGRAM_ID,
        }
        .to_account_metas(None),
    )
}

/// Creates a registered operator, market, reserve vault, and operator USDC ATA.
/// `operator_tokens` is the initial USDC balance in the operator's ATA.
pub fn setup_test_reserve(
    ctx: &mut TestContext,
    operator_tokens: u64,
) -> ReserveSetup {
    install_expected_usdc_mint(ctx);

    let admin = Keypair::new();
    let operator = Keypair::new();

    ctx.svm
        .airdrop(&admin.pubkey(), FUNDING_AIRDROP)
        .expect("failed to fund admin");

    ctx.svm
        .airdrop(&operator.pubkey(), FUNDING_AIRDROP)
        .expect("failed to fund operator");

    let config = create_config(ctx, admin.pubkey());
    let (operator_pda, _) = operator_pda(&ctx.program_id, &operator.pubkey());

    let register_ix = register_operator_instruction(
        ctx,
        &admin.pubkey(),
        &operator.pubkey(),
        &config,
        &operator_pda,
    );

    let register_result = ctx.send(&[register_ix], &[&admin, &operator]);
    assert!(
        register_result.is_ok(),
        "Operator registration failed: {:?}",
        register_result.err()
    );

    let params = CreateMarketParams::new(Keypair::new().pubkey());
    let addresses = market_addresses(&ctx.program_id, &operator.pubkey(), &EXPECTED_MINT, &params);

    let create_ix =
        create_market_instruction(&ctx.program_id, &operator.pubkey(), &EXPECTED_MINT, &params);

    let create_result = ctx.send(&[create_ix], &[&operator]);
    assert!(
        create_result.is_ok(),
        "Market creation failed: {:?}",
        create_result.err()
    );

    let operator_ata = fund_token_account(ctx, &EXPECTED_MINT, &operator.pubkey(), operator_tokens);

    ReserveSetup {
        operator,
        admin,
        mint: EXPECTED_MINT,
        market: addresses.market,
        reserve: addresses.reserve,
        reserve_vault: addresses.reserve_vault,
        operator_ata,
        operator_pda,
        config,
    }
}

pub fn send_fund_reserve(
    ctx: &mut TestContext,
    setup: &ReserveSetup,
    amount: u64,
) -> litesvm::types::TransactionResult {
    let ix = fund_reserve_instruction(ReserveInstructionArgs {
        program_id: ctx.program_id,
        operator: setup.operator.pubkey(),
        operator_pda: setup.operator_pda,
        market: setup.market,
        reserve: setup.reserve,
        settlement_mint: setup.mint,
        reserve_vault: setup.reserve_vault,
        operator_ata: setup.operator_ata,
        amount,
    });

    ctx.send(&[ix], &[&setup.operator])
}

pub fn withdraw_reserve_instruction(
    params: ReserveInstructionArgs
) -> anchor_lang::solana_program::instruction::Instruction {
    anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
        params.program_id,
        &saphire::instruction::WithdrawReserve {
            amount: params.amount,
        }
        .data(),
        saphire::accounts::WithdrawReserve {
            operator: params.operator,
            operator_pda: params.operator_pda,
            market: params.market,
            reserve: params.reserve,
            settlement_mint: params.settlement_mint,
            reserve_vault: params.reserve_vault,
            operator_ata: params.operator_ata,
            token_program: TOKEN_PROGRAM_ID,
        }
        .to_account_metas(None),
    )
}

/// Sends withdraw_reserve signed by the registered operator.
pub fn send_withdraw_reserve(
    ctx: &mut TestContext,
    setup: &ReserveSetup,
    amount: u64,
) -> litesvm::types::TransactionResult {
    let ix = withdraw_reserve_instruction(ReserveInstructionArgs {
        program_id: ctx.program_id,
        operator: setup.operator.pubkey(),
        operator_pda: setup.operator_pda,
        market: setup.market,
        reserve: setup.reserve,
        settlement_mint: setup.mint,
        reserve_vault: setup.reserve_vault,
        operator_ata: setup.operator_ata,
        amount,
    });

    ctx.send(&[ix], &[&setup.operator])
}

/// Modifies the committed amount in the Reserve account for testing.
/// This is a fixture-only state manipulation, not a program instruction.
pub fn set_reserve_committed(
    ctx: &mut TestContext,
    reserve_address: &Pubkey,
    committed: u64,
) {
    let mut reserve: Reserve = ctx.fetch(reserve_address);
    reserve.committed = committed;

    let mut data = Vec::new();
    reserve
        .try_serialize(&mut data)
        .expect("failed to serialize Reserve");

    let mut account = ctx
        .svm
        .get_account(reserve_address)
        .expect("Reserve account not found");

    account.data = data;

    ctx.svm
        .set_account(*reserve_address, account)
        .expect("failed to update Reserve account");
}
