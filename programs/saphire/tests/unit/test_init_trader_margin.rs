use {
    crate::fixtures::{
        create_test_mint, init_test_trader_margin, new_funded_trader, trader_margin_addresses,
        TestContext,
    },
    anchor_lang::{prelude::Pubkey, solana_program::program_pack::Pack},
    anchor_spl::token::ID as TOKEN_PROGRAM_ID,
    litesvm_token::spl_token::state::Account as SplTokenAccount,
    saphire::state::TraderMargin,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

struct InitTraderMarginTestContext {
    ctx: TestContext,
    trader: Keypair,
    // TODO(#9): replace with a real Market account once Segment A lands `create_market`.
    market: Pubkey,
    mint: Pubkey,
}

impl InitTraderMarginTestContext {
    fn new() -> Self {
        let mut ctx = TestContext::new();
        let trader = new_funded_trader(&mut ctx);
        let mint = create_test_mint(&mut ctx);
        Self {
            ctx,
            trader,
            market: Pubkey::new_unique(),
            mint,
        }
    }

    #[allow(clippy::result_large_err)]
    fn init(&mut self) -> litesvm::types::TransactionResult {
        init_test_trader_margin(&mut self.ctx, &self.trader, self.market, self.mint)
    }
}

#[test]
fn init_trader_margin_creates_margin_and_vault() {
    let mut test = InitTraderMarginTestContext::new();

    let result = test.init();
    assert!(result.is_ok(), "init_trader_margin failed: {result:?}");

    let addresses = trader_margin_addresses(
        &test.ctx.program_id,
        &test.market,
        &test.trader.pubkey(),
        &test.mint,
    );

    let trader_margin: TraderMargin = test.ctx.fetch(&addresses.trader_margin);
    assert_eq!(trader_margin.market, test.market);
    assert_eq!(trader_margin.trader, test.trader.pubkey());
    assert_eq!(trader_margin.vault, addresses.margin_vault);
    assert_eq!(trader_margin.balance, 0);
    assert_eq!(trader_margin.locked, 0);
    assert_eq!(trader_margin.open_positions, 0);
    assert_eq!(trader_margin.bump, addresses.bump);

    let vault_account = test
        .ctx
        .svm
        .get_account(&addresses.margin_vault)
        .expect("margin vault was not created");
    assert_eq!(vault_account.owner, TOKEN_PROGRAM_ID);

    let vault = SplTokenAccount::unpack(&vault_account.data).expect("failed to unpack vault");
    assert_eq!(vault.mint, test.mint);
    assert_eq!(
        vault.owner, addresses.trader_margin,
        "vault authority must be the TraderMargin PDA"
    );
    assert_eq!(vault.amount, 0);
}

#[test]
fn init_trader_margin_rejects_duplicate() {
    let mut test = InitTraderMarginTestContext::new();

    let first = test.init();
    assert!(first.is_ok(), "first init failed: {first:?}");

    // A new blockhash so the second transaction is not deduplicated as identical.
    test.ctx.svm.expire_blockhash();

    let second = test.init();
    let err = second.expect_err("second init for the same market and trader should fail");
    assert!(
        err.meta
            .logs
            .iter()
            .any(|log| log.contains("already in use")),
        "expected 'already in use', logs: {:#?}",
        err.meta.logs,
    );
}

#[test]
fn init_trader_margin_is_per_trader_and_per_market() {
    let mut test = InitTraderMarginTestContext::new();
    let other_trader = new_funded_trader(&mut test.ctx);
    let other_market = Pubkey::new_unique();

    let results = [
        init_test_trader_margin(&mut test.ctx, &test.trader, test.market, test.mint),
        init_test_trader_margin(&mut test.ctx, &other_trader, test.market, test.mint),
        init_test_trader_margin(&mut test.ctx, &test.trader, other_market, test.mint),
    ];
    for result in &results {
        assert!(result.is_ok(), "init_trader_margin failed: {result:?}");
    }

    let program_id = test.ctx.program_id;
    let margins = [
        (test.market, test.trader.pubkey()),
        (test.market, other_trader.pubkey()),
        (other_market, test.trader.pubkey()),
    ]
    .map(|(market, trader)| {
        let address =
            trader_margin_addresses(&program_id, &market, &trader, &test.mint).trader_margin;
        let trader_margin: TraderMargin = test.ctx.fetch(&address);
        assert_eq!(
            (trader_margin.market, trader_margin.trader),
            (market, trader)
        );
        address
    });
    assert_ne!(margins[0], margins[1]);
    assert_ne!(margins[0], margins[2]);
}

#[test]
fn init_trader_margin_requires_trader_signature() {
    let mut test = InitTraderMarginTestContext::new();

    let mut instruction = crate::fixtures::init_trader_margin_instruction(
        test.ctx.program_id,
        test.trader.pubkey(),
        test.market,
        test.mint,
    );
    // The trader's key is in the accounts but only the fee payer signs.
    instruction.accounts[0].is_signer = false;

    let result = test.ctx.send(&[instruction], &[]);
    let err = result.expect_err("init without the trader's signature should fail");
    assert!(
        err.meta
            .logs
            .iter()
            .any(|log| log.contains("AccountNotSigner")),
        "expected AccountNotSigner, logs: {:#?}",
        err.meta.logs,
    );
}
