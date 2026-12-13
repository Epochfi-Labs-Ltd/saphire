use anchor_lang::{
    prelude::Pubkey, solana_program::instruction::Instruction, InstructionData, ToAccountMetas,
};
use anchor_spl::{
    associated_token::{get_associated_token_address_with_program_id, ID as ATA_PROGRAM_ID},
    token::ID as TOKEN_PROGRAM_ID,
};
use saphire::state::{
    Config, Market, MarketStatus, Position, PositionStatus, Quote, Reserve, Side, Trader,
    TraderMargin,
};
use solana_keypair::Keypair;
use solana_signer::Signer;

use crate::fixtures::{
    admit_trader_instruction, create_market_instruction, eligibility_pda,
    fixing::{fixing_addresses, publish_fixing_instruction, FixingArgs},
    fund_reserve_instruction, fund_token_account, init_trader_margin_instruction,
    install_expected_usdc_mint, market_addresses, open_position_instruction, operator_pda,
    position_address,
    quote::publish_quote_ix,
    quote::PublishQuoteArgs,
    quote_address, register_operator_instruction, set_clock, settle_position_instruction,
    token_balance, trader_margin_addresses, ts, ts_hm, withdraw_reserve_instruction,
    CreateMarketParams, DepositWithdrawAccounts, MarginTransfer, ReserveInstructionArgs,
    TestContext, EXPECTED_MINT,
};

const USDC: u64 = 1_000_000;
const PROTOCOL_FEE_BPS: u16 = 1;
const RATE_CEILING: u64 = 250_000;
const OPERATOR_WALLET: u64 = 1_000_000 * USDC;
const RESERVE_FUNDING: u64 = 600_000 * USDC;
const TRADER_WALLET: u64 = 50_000 * USDC;
const NOTIONAL: u64 = 1_000_000 * USDC;
const FIXED_MID: u64 = 40_500;
const HALF_SPREAD_BPS: u16 = 2;
const MAX_AT_QUOTE: u64 = 2_000_000 * USDC;
const K: u64 = 40_700;
const LOCK: u64 = 20_000 * USDC;
const SOFR_REALISED: u64 = 43_000;
const PAYOUT: u64 = 568_611_111;
const CLOSE_MID: u64 = 42_500;
const CLOSE_PNL: u64 = 395_555_555;
const GRACE_DAYS: i64 = 5;

struct Lifecycle {
    ctx: TestContext,
    admin: Keypair,
    operator: Keypair,
    trader: Keypair,
    config: Pubkey,
    fee_vault: Pubkey,
    operator_registration: Pubkey,
    market: Pubkey,
    reserve: Pubkey,
    reserve_vault: Pubkey,
    quote: Pubkey,
    eligibility: Pubkey,
    trader_margin: Pubkey,
    margin_vault: Pubkey,
    operator_wallet: Pubkey,
    trader_wallet: Pubkey,
    params: CreateMarketParams,
    step: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Balances {
    trader_wallet: u64,
    margin_balance: u64,
    margin_locked: u64,
    reserve_balance: u64,
    reserve_committed: u64,
    operator_wallet: u64,
    open_interest: u64,
}

fn usdc(amount: u64) -> String {
    format!("{}.{:06}", amount / USDC, amount % USDC)
}

fn date(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let (y, m, d) = fra_math::civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

impl Lifecycle {
    fn new() -> Self {
        let mut ctx = TestContext::new();
        install_expected_usdc_mint(&mut ctx);

        let admin = Keypair::new();
        let operator = Keypair::new();
        let trader = Keypair::new();
        for key in [&admin, &operator, &trader] {
            ctx.svm
                .airdrop(&key.pubkey(), 5_000_000_000)
                .expect("airdrop failed");
        }

        let mut params = CreateMarketParams::new(Keypair::new().pubkey());
        params.tenor_months = 3;
        params.index_start_date = ts(2026, 11, 19);

        let program_id = ctx.program_id;
        let addresses = market_addresses(&program_id, &operator.pubkey(), &EXPECTED_MINT, &params);
        let fee_vault = get_associated_token_address_with_program_id(
            &addresses.config,
            &EXPECTED_MINT,
            &TOKEN_PROGRAM_ID,
        );
        let (operator_registration, _) = operator_pda(&program_id, &operator.pubkey());
        let (quote, _) = quote_address(&program_id, &addresses.market);
        let (eligibility, _) = eligibility_pda(&program_id, &addresses.market, &trader.pubkey());
        let margin = trader_margin_addresses(
            &program_id,
            &addresses.market,
            &trader.pubkey(),
            &EXPECTED_MINT,
        );
        let operator_wallet = fund_token_account(
            &mut ctx,
            &EXPECTED_MINT,
            &operator.pubkey(),
            OPERATOR_WALLET,
        );
        let trader_wallet =
            fund_token_account(&mut ctx, &EXPECTED_MINT, &trader.pubkey(), TRADER_WALLET);

        Self {
            ctx,
            admin,
            operator,
            trader,
            config: addresses.config,
            fee_vault,
            operator_registration,
            market: addresses.market,
            reserve: addresses.reserve,
            reserve_vault: addresses.reserve_vault,
            quote,
            eligibility,
            trader_margin: margin.trader_margin,
            margin_vault: margin.margin_vault,
            operator_wallet,
            trader_wallet,
            params,
            step: 0,
        }
    }

    fn send(
        &mut self,
        step: &str,
        ix: Instruction,
        signers: &[&Keypair],
    ) {
        self.ctx.svm.expire_blockhash();
        if let Err(err) = self.ctx.send(&[ix], signers) {
            panic!("{step} failed: {:?}\n{}", err.err, err.meta.logs.join("\n"));
        }
        self.step += 1;
        println!("\n== {}. {step}", self.step);
    }

    fn refused(
        &mut self,
        step: &str,
        ix: Instruction,
        signers: &[&Keypair],
        error: &str,
    ) {
        self.ctx.svm.expire_blockhash();
        let err = self
            .ctx
            .send(&[ix], signers)
            .expect_err("instruction should be refused");
        let logs = err.meta.logs.join("\n");
        assert!(logs.contains(error), "expected {error}, got:\n{logs}");
        println!("\n== {step}: refused with {error}");
    }

    fn travel_to(
        &mut self,
        unix: i64,
    ) {
        set_clock(&mut self.ctx, unix);
        println!("\n>> clock moved to {}", date(unix));
    }

    fn now(&self) -> i64 {
        self.ctx
            .svm
            .get_sysvar::<anchor_lang::prelude::Clock>()
            .unix_timestamp
    }

    fn balances(&self) -> Balances {
        let margin = self
            .ctx
            .svm
            .get_account(&self.trader_margin)
            .map(|_| self.ctx.fetch::<TraderMargin>(&self.trader_margin));
        let reserve: Reserve = self.ctx.fetch(&self.reserve);
        let market: Market = self.ctx.fetch(&self.market);
        Balances {
            trader_wallet: token_balance(&self.ctx, &self.trader_wallet),
            margin_balance: margin.as_ref().map_or(0, |m| m.balance),
            margin_locked: margin.as_ref().map_or(0, |m| m.locked),
            reserve_balance: reserve.balance,
            reserve_committed: reserve.committed,
            operator_wallet: token_balance(&self.ctx, &self.operator_wallet),
            open_interest: market.open_interest,
        }
    }

    fn check(&self) -> Balances {
        let b = self.balances();
        if self.ctx.svm.get_account(&self.trader_margin).is_some() {
            assert_eq!(
                b.margin_balance,
                token_balance(&self.ctx, &self.margin_vault)
            );
            assert!(b.margin_locked <= b.margin_balance);
        }
        assert_eq!(
            b.reserve_balance,
            token_balance(&self.ctx, &self.reserve_vault)
        );
        assert!(b.reserve_committed <= b.reserve_balance);
        let held = token_balance(&self.ctx, &self.reserve_vault)
            + self
                .ctx
                .svm
                .get_account(&self.margin_vault)
                .map_or(0, |_| token_balance(&self.ctx, &self.margin_vault));
        assert_eq!(
            held + b.trader_wallet + b.operator_wallet,
            OPERATOR_WALLET + TRADER_WALLET,
            "USDC is conserved"
        );
        println!(
            "   trader wallet {:>16} | margin {:>14} (locked {:>12}) | reserve {:>14} (committed {:>12}) | operator wallet {:>16} | OI {:>16}",
            usdc(b.trader_wallet),
            usdc(b.margin_balance),
            usdc(b.margin_locked),
            usdc(b.reserve_balance),
            usdc(b.reserve_committed),
            usdc(b.operator_wallet),
            usdc(b.open_interest),
        );
        b
    }

    fn init_config(&mut self) {
        let ix = Instruction::new_with_bytes(
            self.ctx.program_id,
            &saphire::instruction::InitConfig {
                protocol_fee_bps: PROTOCOL_FEE_BPS,
                rate_ceiling: RATE_CEILING,
            }
            .data(),
            saphire::accounts::InitConfig {
                admin: self.admin.pubkey(),
                config: self.config,
                mint_address: EXPECTED_MINT,
                fee_vault: self.fee_vault,
                system_program: anchor_lang::system_program::ID,
                token_program: TOKEN_PROGRAM_ID,
                associated_token_program: ATA_PROGRAM_ID,
            }
            .to_account_metas(None),
        );
        let admin = self.admin.insecure_clone();
        self.send("admin: init_config (fee 1 bp, ceiling 25%)", ix, &[&admin]);
    }

    fn register_operator(&mut self) {
        let ix = register_operator_instruction(
            &self.ctx,
            &self.admin.pubkey(),
            &self.operator.pubkey(),
            &self.config,
            &self.operator_registration,
        );
        let (admin, operator) = (self.admin.insecure_clone(), self.operator.insecure_clone());
        self.send("admin: register_operator", ix, &[&admin, &operator]);
    }

    fn create_market(&mut self) {
        let ix = create_market_instruction(
            &self.ctx.program_id,
            &self.operator.pubkey(),
            &EXPECTED_MINT,
            &self.params,
        );
        let operator = self.operator.insecure_clone();
        self.send("operator: create_market SOFR/USDC 3x3", ix, &[&operator]);
    }

    fn reserve_args(
        &self,
        amount: u64,
    ) -> ReserveInstructionArgs {
        ReserveInstructionArgs {
            program_id: self.ctx.program_id,
            operator: self.operator.pubkey(),
            operator_pda: self.operator_registration,
            market: self.market,
            reserve: self.reserve,
            settlement_mint: EXPECTED_MINT,
            reserve_vault: self.reserve_vault,
            operator_ata: self.operator_wallet,
            amount,
        }
    }

    fn fund_reserve(
        &mut self,
        amount: u64,
    ) {
        let ix = fund_reserve_instruction(self.reserve_args(amount));
        let operator = self.operator.insecure_clone();
        self.send(
            &format!("operator: fund_reserve {}", usdc(amount)),
            ix,
            &[&operator],
        );
    }

    fn publish_quote(
        &mut self,
        fixed_mid: u64,
    ) {
        let program_id = self.ctx.program_id;
        let operator_key = self.operator.pubkey();
        let ix = publish_quote_ix(PublishQuoteArgs {
            program_id: &program_id,
            operator: &operator_key,
            operator_pda: &self.operator_registration,
            market: &self.market,
            config: &self.config,
            quote: &self.quote,
            fixed_mid,
            half_spread_bps: HALF_SPREAD_BPS,
            max_notional_at_quote: MAX_AT_QUOTE,
        });
        let operator = self.operator.insecure_clone();
        self.send(
            &format!(
                "operator: publish_quote {}.{:04}% +/- 2 bp",
                fixed_mid / 10_000,
                fixed_mid % 10_000
            ),
            ix,
            &[&operator],
        );
    }

    fn admit_trader(&mut self) {
        let ix = admit_trader_instruction(
            &self.ctx,
            &self.operator.pubkey(),
            &self.operator_registration,
            &self.trader.pubkey(),
            &EXPECTED_MINT,
            &self.market,
            &self.eligibility,
        );
        let operator = self.operator.insecure_clone();
        self.send("operator: admit_trader", ix, &[&operator]);
    }

    fn init_trader_margin(&mut self) {
        let ix = init_trader_margin_instruction(
            self.ctx.program_id,
            self.trader.pubkey(),
            self.market,
            EXPECTED_MINT,
        );
        let trader = self.trader.insecure_clone();
        self.send("trader: init_trader_margin", ix, &[&trader]);
    }

    fn margin_transfer(
        &mut self,
        step: &str,
        direction: MarginTransfer,
        amount: u64,
    ) {
        let accounts = DepositWithdrawAccounts {
            trader: self.trader.pubkey(),
            trader_margin: self.trader_margin,
            margin_vault: self.margin_vault,
            settlement_mint: EXPECTED_MINT,
            trader_token_account: self.trader_wallet,
        };
        let ix = crate::fixtures::deposit_withdraw_instruction(
            self.ctx.program_id,
            direction,
            &accounts,
            amount,
        );
        let trader = self.trader.insecure_clone();
        self.send(&format!("{step} {}", usdc(amount)), ix, &[&trader]);
    }

    fn open_position(&mut self) -> Pubkey {
        let market: Market = self.ctx.fetch(&self.market);
        let (position, _) = position_address(
            &self.ctx.program_id,
            &self.market,
            &self.trader.pubkey(),
            market.position_count,
        );
        let ix = open_position_instruction(
            self.ctx.program_id,
            saphire::accounts::OpenPosition {
                trader: self.trader.pubkey(),
                config: self.config,
                market: self.market,
                quote: self.quote,
                trader_margin: self.trader_margin,
                reserve: self.reserve,
                position,
                system_program: anchor_lang::system_program::ID,
            },
            Side::PayFixed,
            NOTIONAL,
        );
        let trader = self.trader.insecure_clone();
        self.send(
            &format!("trader: open_position pay-fixed {}", usdc(NOTIONAL)),
            ix,
            &[&trader],
        );
        position
    }

    fn publish_fixing(
        &mut self,
        position: &Position,
    ) {
        let program_id = self.ctx.program_id;
        let operator_key = self.operator.pubkey();
        let ix = publish_fixing_instruction(FixingArgs {
            program_id: &program_id,
            operator: &operator_key,
            operator_pda: &self.operator_registration,
            config: &self.config,
            market: &self.market,
            period_start: position.period_start,
            period_end: position.period_end,
            rate: SOFR_REALISED,
            source_hash: [7; 32],
        });
        let operator = self.operator.insecure_clone();
        self.send("operator: publish_fixing 4.3000%", ix, &[&operator]);
    }

    fn settle(
        &mut self,
        position: Pubkey,
        terms: &Position,
    ) {
        let (fixing, _) = fixing_addresses(
            &self.ctx.program_id,
            &self.market,
            terms.period_start,
            terms.period_end,
        );
        let ix = settle_position_instruction(
            self.ctx.program_id,
            saphire::accounts::SettlePosition {
                market: self.market,
                reserve: self.reserve,
                reserve_vault: self.reserve_vault,
                trader_margin: self.trader_margin,
                margin_vault: self.margin_vault,
                settlement_mint: EXPECTED_MINT,
                position,
                fixing,
                token_program: TOKEN_PROGRAM_ID,
            },
        );
        self.send("anyone (keeper): settle_position", ix, &[]);
    }

    fn close(
        &mut self,
        position: Pubkey,
    ) {
        let ix = crate::fixtures::close_position_instruction(
            self.ctx.program_id,
            saphire::accounts::ClosePosition {
                trader: self.trader.pubkey(),
                market: self.market,
                quote: self.quote,
                trader_margin: self.trader_margin,
                margin_vault: self.margin_vault,
                reserve: self.reserve,
                reserve_vault: self.reserve_vault,
                settlement_mint: EXPECTED_MINT,
                position,
                token_program: TOKEN_PROGRAM_ID,
            },
        );
        let trader = self.trader.insecure_clone();
        self.send("trader: close_position early", ix, &[&trader]);
    }

    fn unwind_ix(
        &self,
        position: Pubkey,
        terms: &Position,
    ) -> Instruction {
        let (fixing, _) = fixing_addresses(
            &self.ctx.program_id,
            &self.market,
            terms.period_start,
            terms.period_end,
        );
        crate::fixtures::unwind_position_instruction(
            self.ctx.program_id,
            saphire::accounts::UnwindPosition {
                market: self.market,
                reserve: self.reserve,
                trader_margin: self.trader_margin,
                position,
                fixing,
            },
        )
    }

    fn withdraw_all(&mut self) {
        let b = self.balances();
        self.margin_transfer(
            "trader: withdraw_margin",
            MarginTransfer::Withdraw,
            b.margin_balance,
        );
        self.withdraw_reserve(b.reserve_balance);
        let b = self.check();
        assert_eq!(b.margin_balance, 0);
        assert_eq!(b.reserve_balance, 0);
    }

    fn withdraw_reserve(
        &mut self,
        amount: u64,
    ) {
        let ix = withdraw_reserve_instruction(self.reserve_args(amount));
        let operator = self.operator.insecure_clone();
        self.send(
            &format!("operator: withdraw_reserve {}", usdc(amount)),
            ix,
            &[&operator],
        );
    }
}

fn open_position_on_a_fresh_market(title: &str) -> (Lifecycle, Pubkey, Position) {
    println!("\n######## {title}");
    let mut world = Lifecycle::new();
    let trade_time = ts_hm(2026, 11, 19, 15, 0);
    world.travel_to(trade_time);

    world.init_config();
    let config: Config = world.ctx.fetch(&world.config);
    assert_eq!(config.authority, world.admin.pubkey());
    assert_eq!(config.fee_vault, world.fee_vault);
    assert!(!config.paused);

    world.register_operator();
    world.create_market();
    let market: Market = world.ctx.fetch(&world.market);
    assert_eq!(market.operator, world.operator.pubkey());
    assert_eq!(market.status, MarketStatus::Active);
    world.check();

    world.fund_reserve(RESERVE_FUNDING);
    let b = world.check();
    assert_eq!(b.reserve_balance, RESERVE_FUNDING);
    assert_eq!(b.operator_wallet, OPERATOR_WALLET - RESERVE_FUNDING);

    world.publish_quote(FIXED_MID);
    let quote: Quote = world.ctx.fetch(&world.quote);
    assert_eq!(quote.fixed_mid, FIXED_MID);
    assert_eq!(quote.published_at, trade_time);

    world.admit_trader();
    let eligibility: Trader = world.ctx.fetch(&world.eligibility);
    assert!(eligibility.is_allowed);

    world.init_trader_margin();
    world.margin_transfer(
        "trader: deposit_margin",
        MarginTransfer::Deposit,
        TRADER_WALLET,
    );
    let b = world.check();
    assert_eq!(b.margin_balance, TRADER_WALLET);
    assert_eq!(b.trader_wallet, 0);

    let position = world.open_position();
    let terms: Position = world.ctx.fetch(&position);
    println!(
        "   position: K {}.{:04}% | period {} -> {} ({} days) | lock {} | commit {}",
        terms.fixed_rate / 10_000,
        terms.fixed_rate % 10_000,
        date(terms.period_start),
        date(terms.period_end),
        terms.day_count_days,
        usdc(terms.locked_margin),
        usdc(terms.committed_reserve),
    );
    assert_eq!(terms.status, PositionStatus::Open);
    assert_eq!(terms.fixed_rate, K);
    assert_eq!(terms.period_start, ts(2027, 2, 19));
    assert_eq!(terms.period_end, ts(2027, 5, 19));
    assert_eq!(terms.day_count_days, 89);
    assert_eq!(terms.locked_margin, LOCK);
    assert_eq!(terms.committed_reserve, LOCK);
    let b = world.check();
    assert_eq!(b.margin_locked, LOCK);
    assert_eq!(b.reserve_committed, LOCK);
    assert_eq!(b.open_interest, NOTIONAL);

    (world, position, terms)
}

#[test]
fn lifecycle_open_fast_forward_settle_withdraw() {
    let (mut world, position, terms) =
        open_position_on_a_fresh_market("open -> fast-forward -> fixing -> settle");

    world.travel_to(terms.period_start);
    println!("   position is live: the rate period has started");
    world.check();

    world.travel_to(terms.period_end);
    world.publish_fixing(&terms);
    world.settle(position, &terms);
    let settled: Position = world.ctx.fetch(&position);
    println!(
        "   settled: SOFR 4.3000% vs K 4.0700% over 89 days -> {} USDC to the trader",
        usdc(settled.settled_amount as u64)
    );
    assert_eq!(settled.status, PositionStatus::Settled);
    assert_eq!(settled.settled_amount, PAYOUT as i64);
    assert_eq!(settled.settled_at, world.now());
    let b = world.check();
    assert_eq!(b.margin_balance, TRADER_WALLET + PAYOUT);
    assert_eq!(b.margin_locked, 0);
    assert_eq!(b.reserve_balance, RESERVE_FUNDING - PAYOUT);
    assert_eq!(b.reserve_committed, 0);
    assert_eq!(b.open_interest, 0);

    world.margin_transfer(
        "trader: withdraw_margin",
        MarginTransfer::Withdraw,
        TRADER_WALLET + PAYOUT,
    );
    world.withdraw_reserve(RESERVE_FUNDING - PAYOUT);
    let b = world.check();
    assert_eq!(b.trader_wallet, TRADER_WALLET + PAYOUT);
    assert_eq!(b.operator_wallet, OPERATOR_WALLET - PAYOUT);
    assert_eq!(b.margin_balance, 0);
    assert_eq!(b.reserve_balance, 0);
}

#[test]
fn lifecycle_open_close_early_withdraw() {
    let (mut world, position, terms) =
        open_position_on_a_fresh_market("open -> fast-forward 4 weeks -> close early");

    world.travel_to(ts_hm(2026, 12, 17, 15, 0));
    world.publish_quote(CLOSE_MID);
    world.close(position);
    let closed: Position = world.ctx.fetch(&position);
    println!(
        "   closed at receive-fixed 4.2300% vs K 4.0700% over 89 days -> {} USDC to the trader (early-close fee not charged yet, #52)",
        usdc(CLOSE_PNL)
    );
    assert_eq!(closed.status, PositionStatus::Closed);
    assert_eq!(closed.settled_amount, CLOSE_PNL as i64);
    let b = world.check();
    assert_eq!(b.margin_balance, TRADER_WALLET + CLOSE_PNL);
    assert_eq!(b.margin_locked, 0);
    assert_eq!(b.reserve_balance, RESERVE_FUNDING - CLOSE_PNL);
    assert_eq!(b.reserve_committed, 0);
    assert_eq!(b.open_interest, 0);

    world.travel_to(terms.period_end);
    let after: Position = world.ctx.fetch(&position);
    assert_eq!(after.status, PositionStatus::Closed);

    world.withdraw_all();
    let b = world.balances();
    assert_eq!(b.trader_wallet, TRADER_WALLET + CLOSE_PNL);
    assert_eq!(b.operator_wallet, OPERATOR_WALLET - CLOSE_PNL);
}

#[test]
fn lifecycle_open_no_fixing_unwind_withdraw() {
    let (mut world, position, terms) = open_position_on_a_fresh_market(
        "open -> fast-forward past period end, no fixing -> unwind",
    );

    world.travel_to(terms.period_end);
    let ix = world.unwind_ix(position, &terms);
    world.refused(
        "anyone: unwind_position inside the grace period",
        ix,
        &[],
        "GraceNotElapsed",
    );

    world.travel_to(terms.period_end + GRACE_DAYS * 86_400);
    let ix = world.unwind_ix(position, &terms);
    world.send(
        "anyone (keeper): unwind_position, no fixing after 5 days",
        ix,
        &[],
    );
    let unwound: Position = world.ctx.fetch(&position);
    println!("   unwound: locks released, no PnL");
    assert_eq!(unwound.status, PositionStatus::Unwound);
    assert_eq!(unwound.settled_amount, 0);
    let b = world.check();
    assert_eq!(b.margin_balance, TRADER_WALLET);
    assert_eq!(b.margin_locked, 0);
    assert_eq!(b.reserve_balance, RESERVE_FUNDING);
    assert_eq!(b.reserve_committed, 0);
    assert_eq!(b.open_interest, 0);

    world.withdraw_all();
    let b = world.balances();
    assert_eq!(b.trader_wallet, TRADER_WALLET);
    assert_eq!(b.operator_wallet, OPERATOR_WALLET);
}
