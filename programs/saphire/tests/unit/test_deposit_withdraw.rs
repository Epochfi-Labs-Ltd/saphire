use {
    crate::fixtures::{
        assert_fails_with, create_test_mint, deposit_test_margin, fund_token_account,
        install_anchor_account, send_margin_transfer, setup_test_margin, token_balance,
        withdraw_test_margin, MarginSetup, MarginTransfer, TestContext,
    },
    anchor_lang::{Discriminator, Space},
    litesvm_token::MintTo,
    saphire::state::TraderMargin,
    solana_signer::Signer,
};

const WALLET_TOKENS: u64 = 1_000_000_000;
const DEPOSIT: u64 = 250_000_000;

struct DepositWithdrawTestContext {
    ctx: TestContext,
    setup: MarginSetup,
}

impl DepositWithdrawTestContext {
    fn new() -> Self {
        let mut ctx = TestContext::new();
        let mint = create_test_mint(&mut ctx);
        let setup = setup_test_margin(&mut ctx, mint, WALLET_TOKENS);
        Self { ctx, setup }
    }

    /// Same as `new`, with `DEPOSIT` already in the margin account.
    fn with_deposit() -> Self {
        let mut test = Self::new();
        deposit_test_margin(&mut test.ctx, &test.setup, DEPOSIT).expect("setup deposit failed");
        test
    }

    #[allow(clippy::result_large_err)]
    fn deposit(
        &mut self,
        amount: u64,
    ) -> litesvm::types::TransactionResult {
        deposit_test_margin(&mut self.ctx, &self.setup, amount)
    }

    #[allow(clippy::result_large_err)]
    fn withdraw(
        &mut self,
        amount: u64,
    ) -> litesvm::types::TransactionResult {
        withdraw_test_margin(&mut self.ctx, &self.setup, amount)
    }

    fn margin(&self) -> TraderMargin {
        self.ctx.fetch(&self.setup.trader_margin)
    }

    fn vault_tokens(&self) -> u64 {
        token_balance(&self.ctx, &self.setup.margin_vault)
    }

    fn wallet_tokens(&self) -> u64 {
        token_balance(&self.ctx, &self.setup.trader_token_account)
    }

    /// Stands in for open positions until IX-18 exists: writes `locked` directly.
    fn set_locked(
        &mut self,
        locked: u64,
    ) {
        let mut margin = self.margin();
        margin.locked = locked;
        let space = TraderMargin::DISCRIMINATOR.len() + TraderMargin::INIT_SPACE;
        install_anchor_account(&mut self.ctx, self.setup.trader_margin, &margin, space);
    }

    fn assert_unchanged(
        &self,
        balance: u64,
        wallet: u64,
    ) {
        assert_eq!(self.margin().balance, balance, "margin balance changed");
        assert_eq!(self.vault_tokens(), balance, "vault tokens changed");
        assert_eq!(self.wallet_tokens(), wallet, "wallet tokens changed");
    }
}

// ---------- deposit_margin ----------

#[test]
fn deposit_moves_tokens_and_updates_balance() {
    let mut test = DepositWithdrawTestContext::new();

    let result = test.deposit(DEPOSIT);
    assert!(result.is_ok(), "deposit failed: {result:?}");

    let margin = test.margin();
    assert_eq!(margin.balance, DEPOSIT);
    assert_eq!(margin.locked, 0);
    assert_eq!(test.vault_tokens(), DEPOSIT);
    assert_eq!(test.wallet_tokens(), WALLET_TOKENS - DEPOSIT);
}

#[test]
fn deposits_accumulate() {
    let mut test = DepositWithdrawTestContext::new();

    for _ in 0..3 {
        test.deposit(DEPOSIT).expect("deposit failed");
    }

    assert_eq!(test.margin().balance, 3 * DEPOSIT);
    assert_eq!(test.vault_tokens(), 3 * DEPOSIT);
    assert_eq!(test.wallet_tokens(), WALLET_TOKENS - 3 * DEPOSIT);
}

#[test]
fn deposit_rejects_zero() {
    let mut test = DepositWithdrawTestContext::new();

    assert_fails_with(test.deposit(0), "InvalidParams");
    test.assert_unchanged(0, WALLET_TOKENS);
}

#[test]
fn deposit_rejects_more_than_wallet_holds() {
    let mut test = DepositWithdrawTestContext::new();

    assert_fails_with(test.deposit(WALLET_TOKENS + 1), "insufficient funds");
    test.assert_unchanged(0, WALLET_TOKENS);
}

#[test]
fn deposit_rejects_token_account_with_wrong_mint() {
    let mut test = DepositWithdrawTestContext::new();
    let other_mint = create_test_mint(&mut test.ctx);
    let trader = test.setup.trader.pubkey();
    let wrong_mint_account = fund_token_account(&mut test.ctx, &other_mint, &trader, WALLET_TOKENS);

    let mut accounts = test.setup.accounts();
    accounts.trader_token_account = wrong_mint_account;
    let result = send_margin_transfer(
        &mut test.ctx,
        &test.setup.trader,
        MarginTransfer::Deposit,
        &accounts,
        DEPOSIT,
    );

    assert_fails_with(result, "WrongMint");
    test.assert_unchanged(0, WALLET_TOKENS);
}

#[test]
fn deposit_rejects_settlement_mint_that_does_not_match_vault() {
    let mut test = DepositWithdrawTestContext::new();
    let other_mint = create_test_mint(&mut test.ctx);

    let mut accounts = test.setup.accounts();
    accounts.settlement_mint = other_mint;
    let result = send_margin_transfer(
        &mut test.ctx,
        &test.setup.trader,
        MarginTransfer::Deposit,
        &accounts,
        DEPOSIT,
    );

    assert_fails_with(result, "WrongMint");
    test.assert_unchanged(0, WALLET_TOKENS);
}

#[test]
fn deposit_rejects_token_account_owned_by_someone_else() {
    let mut test = DepositWithdrawTestContext::new();
    let mint = test.setup.mint;
    let other = setup_test_margin(&mut test.ctx, mint, WALLET_TOKENS);

    let mut accounts = test.setup.accounts();
    accounts.trader_token_account = other.trader_token_account;
    let result = send_margin_transfer(
        &mut test.ctx,
        &test.setup.trader,
        MarginTransfer::Deposit,
        &accounts,
        DEPOSIT,
    );

    assert_fails_with(result, "NotTrader");
    assert_eq!(
        token_balance(&test.ctx, &other.trader_token_account),
        WALLET_TOKENS
    );
}

#[test]
fn deposit_rejects_another_traders_margin() {
    let mut test = DepositWithdrawTestContext::new();
    let mint = test.setup.mint;
    let imposter = setup_test_margin(&mut test.ctx, mint, WALLET_TOKENS);

    // The imposter pays from their own wallet into the victim's margin account.
    let mut accounts = imposter.accounts();
    accounts.trader_margin = test.setup.trader_margin;
    accounts.margin_vault = test.setup.margin_vault;
    let result = send_margin_transfer(
        &mut test.ctx,
        &imposter.trader,
        MarginTransfer::Deposit,
        &accounts,
        DEPOSIT,
    );

    assert_fails_with(result, "NotTrader");
    test.assert_unchanged(0, WALLET_TOKENS);
}

#[test]
fn deposit_and_withdraw_still_work_after_tokens_are_sent_straight_to_the_vault() {
    let mut test = DepositWithdrawTestContext::with_deposit();
    let donation = 7_000_000;
    MintTo::new(
        &mut test.ctx.svm,
        &test.ctx.payer,
        &test.setup.mint,
        &test.setup.margin_vault,
        donation,
    )
    .send()
    .expect("donation failed");

    test.deposit(DEPOSIT)
        .expect("deposit after donation failed");
    test.withdraw(DEPOSIT)
        .expect("withdraw after donation failed");

    // The donation is never credited to the trader's balance.
    assert_eq!(test.margin().balance, DEPOSIT);
    assert_eq!(test.vault_tokens(), DEPOSIT + donation);
}

// ---------- withdraw_margin ----------

#[test]
fn withdraw_returns_tokens_and_updates_balance() {
    let mut test = DepositWithdrawTestContext::with_deposit();
    let amount = 100_000_000;

    let result = test.withdraw(amount);
    assert!(result.is_ok(), "withdraw failed: {result:?}");

    assert_eq!(test.margin().balance, DEPOSIT - amount);
    assert_eq!(test.vault_tokens(), DEPOSIT - amount);
    assert_eq!(test.wallet_tokens(), WALLET_TOKENS - DEPOSIT + amount);
}

#[test]
fn withdraw_full_balance() {
    let mut test = DepositWithdrawTestContext::with_deposit();

    test.withdraw(DEPOSIT).expect("full withdraw failed");

    assert_eq!(test.margin().balance, 0);
    assert_eq!(test.vault_tokens(), 0);
    assert_eq!(test.wallet_tokens(), WALLET_TOKENS);
}

#[test]
fn withdraw_rejects_zero() {
    let mut test = DepositWithdrawTestContext::with_deposit();

    assert_fails_with(test.withdraw(0), "InvalidParams");
    test.assert_unchanged(DEPOSIT, WALLET_TOKENS - DEPOSIT);
}

#[test]
fn withdraw_rejects_more_than_balance() {
    let mut test = DepositWithdrawTestContext::with_deposit();

    assert_fails_with(test.withdraw(DEPOSIT + 1), "InsufficientFreeMargin");
    test.assert_unchanged(DEPOSIT, WALLET_TOKENS - DEPOSIT);
}

#[test]
fn withdraw_is_limited_to_free_margin_when_some_is_locked() {
    let mut test = DepositWithdrawTestContext::with_deposit();
    let locked = 60_000_000;
    let free = DEPOSIT - locked;
    test.set_locked(locked);

    assert_fails_with(test.withdraw(free + 1), "InsufficientFreeMargin");
    test.assert_unchanged(DEPOSIT, WALLET_TOKENS - DEPOSIT);

    test.withdraw(free)
        .expect("withdrawing exactly the free margin failed");
    let margin = test.margin();
    assert_eq!(margin.balance, locked);
    assert_eq!(margin.locked, locked);
    assert_eq!(margin.free(), 0);
    assert_eq!(test.vault_tokens(), locked);
}

#[test]
fn withdraw_rejects_another_trader() {
    let mut test = DepositWithdrawTestContext::with_deposit();
    let mint = test.setup.mint;
    let imposter = setup_test_margin(&mut test.ctx, mint, 0);

    // The imposter tries to drain the victim's margin into their own wallet.
    let mut accounts = imposter.accounts();
    accounts.trader_margin = test.setup.trader_margin;
    accounts.margin_vault = test.setup.margin_vault;
    let result = send_margin_transfer(
        &mut test.ctx,
        &imposter.trader,
        MarginTransfer::Withdraw,
        &accounts,
        DEPOSIT,
    );

    assert_fails_with(result, "NotTrader");
    test.assert_unchanged(DEPOSIT, WALLET_TOKENS - DEPOSIT);
    assert_eq!(token_balance(&test.ctx, &imposter.trader_token_account), 0);
}

#[test]
fn withdraw_rejects_vault_that_is_not_the_margin_accounts_vault() {
    let mut test = DepositWithdrawTestContext::with_deposit();
    let mint = test.setup.mint;
    let other = setup_test_margin(&mut test.ctx, mint, WALLET_TOKENS);
    deposit_test_margin(&mut test.ctx, &other, DEPOSIT).expect("other deposit failed");

    let mut accounts = test.setup.accounts();
    accounts.margin_vault = other.margin_vault;
    let result = send_margin_transfer(
        &mut test.ctx,
        &test.setup.trader,
        MarginTransfer::Withdraw,
        &accounts,
        DEPOSIT,
    );

    assert_fails_with(result, "ConstraintAddress");
    assert_eq!(token_balance(&test.ctx, &other.margin_vault), DEPOSIT);
    test.assert_unchanged(DEPOSIT, WALLET_TOKENS - DEPOSIT);
}

#[test]
fn withdraw_rejects_destination_with_wrong_mint() {
    let mut test = DepositWithdrawTestContext::with_deposit();
    let other_mint = create_test_mint(&mut test.ctx);
    let trader = test.setup.trader.pubkey();
    let wrong_mint_account = fund_token_account(&mut test.ctx, &other_mint, &trader, 0);

    let mut accounts = test.setup.accounts();
    accounts.trader_token_account = wrong_mint_account;
    let result = send_margin_transfer(
        &mut test.ctx,
        &test.setup.trader,
        MarginTransfer::Withdraw,
        &accounts,
        DEPOSIT,
    );

    assert_fails_with(result, "WrongMint");
    test.assert_unchanged(DEPOSIT, WALLET_TOKENS - DEPOSIT);
}
