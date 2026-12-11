use {
    super::{
        create_config, create_test_market, create_test_mint,
        fixing::{fixing_addresses, publish_fixing_instruction, FixingArgs},
        fund_token_account, init_test_trader_margin, install_anchor_account, market_addresses,
        new_funded_trader, operator_pda, register_operator_instruction, token_balance,
        trader_margin_addresses, update_anchor_account, CreateMarketParams,
        DepositWithdrawAccounts, MarginTransfer, TestContext,
    },
    anchor_lang::{
        prelude::{Clock, Pubkey},
        solana_program::instruction::Instruction,
        InstructionData, Space, ToAccountMetas,
    },
    anchor_spl::token::ID as TOKEN_PROGRAM_ID,
    fra_math::{days_from_civil, derive_period, WeekendOnly, SECONDS_PER_DAY},
    litesvm::types::TransactionResult,
    litesvm_token::MintTo,
    saphire::state::{
        Config, Fixing, Market, MarketStatus, Position, Quote, Reserve, Side, TraderMargin,
    },
    saphire::DealTerms,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

pub const QUOTE_SPACE: usize = 8 + Quote::INIT_SPACE;

pub fn set_clock(
    ctx: &mut TestContext,
    unix_timestamp: i64,
) {
    let mut clock = ctx.svm.get_sysvar::<Clock>();
    clock.unix_timestamp = unix_timestamp;
    ctx.svm.set_sysvar::<Clock>(&clock);
}

pub fn ts(
    year: i64,
    month: u32,
    day: u32,
) -> i64 {
    days_from_civil(year, month, day).expect("invalid date") * SECONDS_PER_DAY
}

pub fn ts_hm(
    year: i64,
    month: u32,
    day: u32,
    hour: i64,
    minute: i64,
) -> i64 {
    ts(year, month, day) + hour * 3_600 + minute * 60
}

pub fn position_address(
    program_id: &Pubkey,
    market: &Pubkey,
    trader: &Pubkey,
    nonce: u64,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(
        &[
            b"position",
            market.as_ref(),
            trader.as_ref(),
            &nonce.to_le_bytes(),
        ],
        program_id,
    )
}

pub fn quote_address(
    program_id: &Pubkey,
    market: &Pubkey,
) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[b"quote", market.as_ref()], program_id)
}

#[derive(Clone)]
pub struct PositionMarketParams {
    pub market: CreateMarketParams,
    pub now: i64,
    pub fixed_mid: u64,
    pub half_spread_bps: u16,
    pub max_notional_at_quote: u64,
    pub reserve_funding: u64,
    pub trader_deposit: u64,
}

impl PositionMarketParams {
    pub fn worked_example() -> Self {
        let mut market = CreateMarketParams::new(Pubkey::new_unique());
        market.start_offset_months = 3;
        market.tenor_months = 3;
        market.min_notional = 1_000_000;
        Self {
            market,
            now: ts_hm(2026, 11, 17, 15, 0),
            fixed_mid: 40_200,
            half_spread_bps: 5,
            max_notional_at_quote: 1_000_000_000_000,
            reserve_funding: 1_000_000_000,
            trader_deposit: 1_000_000,
        }
    }
}

pub struct PositionWorld {
    pub ctx: TestContext,
    pub admin: Keypair,
    pub operator: Keypair,
    pub trader: Keypair,
    pub mint: Pubkey,
    pub config: Pubkey,
    pub market: Pubkey,
    pub reserve: Pubkey,
    pub reserve_vault: Pubkey,
    pub quote: Pubkey,
    pub trader_margin: Pubkey,
    pub margin_vault: Pubkey,
    pub trader_token_account: Pubkey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub margin_balance: u64,
    pub margin_locked: u64,
    pub open_positions: u32,
    pub reserve_balance: u64,
    pub reserve_committed: u64,
    pub open_interest: u64,
    pub position_count: u64,
    pub margin_vault: u64,
    pub reserve_vault: u64,
    pub trader_tokens: u64,
}

impl PositionWorld {
    pub fn new(params: PositionMarketParams) -> Self {
        let mut ctx = TestContext::new();
        set_clock(&mut ctx, params.now);
        let mint = create_test_mint(&mut ctx);

        let admin = Keypair::new();
        let operator = Keypair::new();
        ctx.svm
            .airdrop(&operator.pubkey(), 5_000_000_000)
            .expect("failed to fund operator");
        let config = create_config(&mut ctx, admin.pubkey());
        let (operator_registration, _) = operator_pda(&ctx.program_id, &operator.pubkey());
        let register = register_operator_instruction(
            &ctx,
            &admin.pubkey(),
            &operator.pubkey(),
            &config,
            &operator_registration,
        );
        ctx.send(&[register], &[&admin, &operator])
            .expect("register_operator failed");

        create_test_market(&mut ctx, &operator, &mint, &params.market)
            .expect("create_market failed");
        let addresses =
            market_addresses(&ctx.program_id, &operator.pubkey(), &mint, &params.market);
        let (quote, _) = quote_address(&ctx.program_id, &addresses.market);

        let trader = new_funded_trader(&mut ctx);
        init_test_trader_margin(&mut ctx, &trader, addresses.market, mint)
            .expect("init_trader_margin failed");
        let margin =
            trader_margin_addresses(&ctx.program_id, &addresses.market, &trader.pubkey(), &mint);
        let trader_token_account =
            fund_token_account(&mut ctx, &mint, &trader.pubkey(), params.trader_deposit);

        let mut world = Self {
            ctx,
            admin,
            operator,
            trader,
            mint,
            config,
            market: addresses.market,
            reserve: addresses.reserve,
            reserve_vault: addresses.reserve_vault,
            quote,
            trader_margin: margin.trader_margin,
            margin_vault: margin.margin_vault,
            trader_token_account,
        };
        world.publish_quote(
            params.fixed_mid,
            params.half_spread_bps,
            params.max_notional_at_quote,
        );
        world.fund_reserve(params.reserve_funding);
        world.deposit(params.trader_deposit);
        world
    }

    pub fn now(&self) -> i64 {
        self.ctx.svm.get_sysvar::<Clock>().unix_timestamp
    }

    pub fn set_now(
        &mut self,
        unix_timestamp: i64,
    ) {
        set_clock(&mut self.ctx, unix_timestamp);
    }

    pub fn publish_quote(
        &mut self,
        fixed_mid: u64,
        half_spread_bps: u16,
        max_notional_at_quote: u64,
    ) {
        let published_at = self.now();
        self.install_quote(
            fixed_mid,
            half_spread_bps,
            max_notional_at_quote,
            published_at,
        );
    }

    pub fn install_quote(
        &mut self,
        fixed_mid: u64,
        half_spread_bps: u16,
        max_notional_at_quote: u64,
        published_at: i64,
    ) {
        let (_, bump) = quote_address(&self.ctx.program_id, &self.market);
        let quote = Quote {
            market: self.market,
            fixed_mid,
            half_spread_bps,
            max_notional_at_quote,
            published_at,
            bump,
        };
        install_anchor_account(&mut self.ctx, self.quote, &quote, QUOTE_SPACE);
    }

    pub fn fund_reserve(
        &mut self,
        amount: u64,
    ) {
        MintTo::new(
            &mut self.ctx.svm,
            &self.ctx.payer,
            &self.mint,
            &self.reserve_vault,
            amount,
        )
        .send()
        .expect("failed to mint to reserve vault");
        update_anchor_account::<Reserve>(&mut self.ctx, self.reserve, |reserve| {
            reserve.balance += amount;
        });
    }

    pub fn set_reserve_committed(
        &mut self,
        committed: u64,
    ) {
        update_anchor_account::<Reserve>(&mut self.ctx, self.reserve, |reserve| {
            reserve.committed = committed;
        });
    }

    pub fn deposit(
        &mut self,
        amount: u64,
    ) {
        let accounts = DepositWithdrawAccounts {
            trader: self.trader.pubkey(),
            trader_margin: self.trader_margin,
            margin_vault: self.margin_vault,
            settlement_mint: self.mint,
            trader_token_account: self.trader_token_account,
        };
        let trader = self.trader.insecure_clone();
        super::send_margin_transfer(
            &mut self.ctx,
            &trader,
            MarginTransfer::Deposit,
            &accounts,
            amount,
        )
        .expect("deposit_margin failed");
    }

    pub fn set_paused(
        &mut self,
        paused: bool,
    ) {
        update_anchor_account::<Config>(&mut self.ctx, self.config, |config| {
            config.paused = paused;
        });
    }

    pub fn set_market_status(
        &mut self,
        status: MarketStatus,
    ) {
        update_anchor_account::<Market>(&mut self.ctx, self.market, |market| {
            market.status = status;
        });
    }

    pub fn update_market(
        &mut self,
        update: impl FnOnce(&mut Market),
    ) {
        update_anchor_account::<Market>(&mut self.ctx, self.market, update);
    }

    pub fn position_address(
        &self,
        nonce: u64,
    ) -> Pubkey {
        self.position_address_for(&self.trader.pubkey(), nonce)
    }

    pub fn position_address_for(
        &self,
        trader: &Pubkey,
        nonce: u64,
    ) -> Pubkey {
        position_address(&self.ctx.program_id, &self.market, trader, nonce).0
    }

    pub fn snapshot(&self) -> Snapshot {
        let margin: TraderMargin = self.ctx.fetch(&self.trader_margin);
        let reserve: Reserve = self.ctx.fetch(&self.reserve);
        let market: Market = self.ctx.fetch(&self.market);
        Snapshot {
            margin_balance: margin.balance,
            margin_locked: margin.locked,
            open_positions: margin.open_positions,
            reserve_balance: reserve.balance,
            reserve_committed: reserve.committed,
            open_interest: market.open_interest,
            position_count: market.position_count,
            margin_vault: token_balance(&self.ctx, &self.margin_vault),
            reserve_vault: token_balance(&self.ctx, &self.reserve_vault),
            trader_tokens: token_balance(&self.ctx, &self.trader_token_account),
        }
    }

    pub fn assert_mirrors(&self) {
        let snapshot = self.snapshot();
        assert_eq!(snapshot.margin_balance, snapshot.margin_vault);
        assert_eq!(snapshot.reserve_balance, snapshot.reserve_vault);
    }

    pub fn open_position_accounts(&self) -> saphire::accounts::OpenPosition {
        let market: Market = self.ctx.fetch(&self.market);
        saphire::accounts::OpenPosition {
            trader: self.trader.pubkey(),
            config: self.config,
            market: self.market,
            quote: self.quote,
            trader_margin: self.trader_margin,
            reserve: self.reserve,
            position: self.position_address(market.position_count),
            system_program: anchor_lang::system_program::ID,
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn send_open_position(
        &mut self,
        signer: &Keypair,
        accounts: saphire::accounts::OpenPosition,
        side: Side,
        notional: u64,
    ) -> TransactionResult {
        let instruction = open_position_instruction(self.ctx.program_id, accounts, side, notional);
        self.ctx.svm.expire_blockhash();
        self.ctx.send(&[instruction], &[signer])
    }

    #[allow(clippy::result_large_err)]
    pub fn open_position(
        &mut self,
        side: Side,
        notional: u64,
    ) -> TransactionResult {
        let accounts = self.open_position_accounts();
        let trader = self.trader.insecure_clone();
        self.send_open_position(&trader, accounts, side, notional)
    }

    pub fn deal(
        &self,
        side: Side,
        notional: u64,
    ) -> DealTerms {
        let market: Market = self.ctx.fetch(&self.market);
        let now = self.now();
        let (period_start, period_end) = derive_period(
            now,
            market.start_offset_months,
            market.tenor_months,
            &WeekendOnly,
        )
        .expect("derive_period failed");
        DealTerms {
            side,
            notional,
            fixed_rate: 40_650,
            period_start,
            period_end,
            expires_at: now + 60,
        }
    }

    pub fn open_position_signed_accounts(&self) -> saphire::accounts::OpenPositionSigned {
        let market: Market = self.ctx.fetch(&self.market);
        saphire::accounts::OpenPositionSigned {
            trader: self.trader.pubkey(),
            operator: self.operator.pubkey(),
            config: self.config,
            market: self.market,
            trader_margin: self.trader_margin,
            reserve: self.reserve,
            position: self.position_address(market.position_count),
            system_program: anchor_lang::system_program::ID,
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn send_instruction(
        &mut self,
        instruction: Instruction,
        signers: &[&Keypair],
    ) -> TransactionResult {
        self.ctx.svm.expire_blockhash();
        self.ctx.send(&[instruction], signers)
    }

    #[allow(clippy::result_large_err)]
    pub fn open_position_signed(
        &mut self,
        deal: DealTerms,
    ) -> TransactionResult {
        let instruction = open_position_signed_instruction(
            self.ctx.program_id,
            self.open_position_signed_accounts(),
            deal,
        );
        let trader = self.trader.insecure_clone();
        let operator = self.operator.insecure_clone();
        self.send_instruction(instruction, &[&trader, &operator])
    }

    pub fn close_position_accounts(
        &self,
        position: Pubkey,
    ) -> saphire::accounts::ClosePosition {
        saphire::accounts::ClosePosition {
            trader: self.trader.pubkey(),
            market: self.market,
            quote: self.quote,
            trader_margin: self.trader_margin,
            margin_vault: self.margin_vault,
            reserve: self.reserve,
            reserve_vault: self.reserve_vault,
            settlement_mint: self.mint,
            position,
            token_program: TOKEN_PROGRAM_ID,
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn close_position(
        &mut self,
        position: Pubkey,
    ) -> TransactionResult {
        let instruction =
            close_position_instruction(self.ctx.program_id, self.close_position_accounts(position));
        let trader = self.trader.insecure_clone();
        self.send_instruction(instruction, &[&trader])
    }

    pub fn fixing_address(
        &self,
        position: Pubkey,
    ) -> Pubkey {
        let position: Position = self.ctx.fetch(&position);
        fixing_addresses(
            &self.ctx.program_id,
            &self.market,
            position.period_start,
            position.period_end,
        )
        .0
    }

    pub fn grace_end(
        &self,
        position: Pubkey,
    ) -> i64 {
        let position: Position = self.ctx.fetch(&position);
        let market: Market = self.ctx.fetch(&self.market);
        position.period_end + i64::from(market.fixing_grace_days) * SECONDS_PER_DAY
    }

    #[allow(clippy::result_large_err)]
    pub fn publish_fixing(
        &mut self,
        position: Pubkey,
        rate: u64,
    ) -> TransactionResult {
        let position: Position = self.ctx.fetch(&position);
        let (operator_registration, _) =
            operator_pda(&self.ctx.program_id, &self.operator.pubkey());
        let operator_key = self.operator.pubkey();
        let instruction = publish_fixing_instruction(FixingArgs {
            program_id: &self.ctx.program_id,
            operator: &operator_key,
            operator_pda: &operator_registration,
            config: &self.config,
            market: &self.market,
            period_start: position.period_start,
            period_end: position.period_end,
            rate,
            source_hash: [7; 32],
        });
        let operator = self.operator.insecure_clone();
        self.send_instruction(instruction, &[&operator])
    }

    pub fn install_fixing(
        &mut self,
        position: Pubkey,
        rate: u64,
    ) {
        let terms: Position = self.ctx.fetch(&position);
        let (address, bump) = fixing_addresses(
            &self.ctx.program_id,
            &self.market,
            terms.period_start,
            terms.period_end,
        );
        let fixing = Fixing {
            market: self.market,
            period_start: terms.period_start,
            period_end: terms.period_end,
            rate,
            published_at: self.now(),
            source_hash: [7; 32],
            bump,
        };
        install_anchor_account(&mut self.ctx, address, &fixing, 8 + Fixing::INIT_SPACE);
    }

    pub fn settle_position_accounts(
        &self,
        position: Pubkey,
    ) -> saphire::accounts::SettlePosition {
        saphire::accounts::SettlePosition {
            market: self.market,
            reserve: self.reserve,
            reserve_vault: self.reserve_vault,
            trader_margin: self.trader_margin,
            margin_vault: self.margin_vault,
            settlement_mint: self.mint,
            position,
            fixing: self.fixing_address(position),
            token_program: TOKEN_PROGRAM_ID,
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn settle_position(
        &mut self,
        position: Pubkey,
    ) -> TransactionResult {
        let instruction = settle_position_instruction(
            self.ctx.program_id,
            self.settle_position_accounts(position),
        );
        self.send_instruction(instruction, &[])
    }

    pub fn unwind_position_accounts(
        &self,
        position: Pubkey,
    ) -> saphire::accounts::UnwindPosition {
        saphire::accounts::UnwindPosition {
            market: self.market,
            reserve: self.reserve,
            trader_margin: self.trader_margin,
            position,
            fixing: self.fixing_address(position),
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn unwind_position(
        &mut self,
        position: Pubkey,
    ) -> TransactionResult {
        let instruction = unwind_position_instruction(
            self.ctx.program_id,
            self.unwind_position_accounts(position),
        );
        self.send_instruction(instruction, &[])
    }
}

pub fn settle_position_instruction(
    program_id: Pubkey,
    accounts: saphire::accounts::SettlePosition,
) -> Instruction {
    Instruction::new_with_bytes(
        program_id,
        &saphire::instruction::SettlePosition {}.data(),
        accounts.to_account_metas(None),
    )
}

pub fn settle_test_position(
    world: &mut PositionWorld,
    position: Pubkey,
) {
    world
        .settle_position(position)
        .expect("settle_position failed");
}

pub fn unwind_position_instruction(
    program_id: Pubkey,
    accounts: saphire::accounts::UnwindPosition,
) -> Instruction {
    Instruction::new_with_bytes(
        program_id,
        &saphire::instruction::UnwindPosition {}.data(),
        accounts.to_account_metas(None),
    )
}

pub fn unwind_test_position(
    world: &mut PositionWorld,
    position: Pubkey,
) {
    world
        .unwind_position(position)
        .expect("unwind_position failed");
}

pub fn close_position_instruction(
    program_id: Pubkey,
    accounts: saphire::accounts::ClosePosition,
) -> Instruction {
    Instruction::new_with_bytes(
        program_id,
        &saphire::instruction::ClosePosition {}.data(),
        accounts.to_account_metas(None),
    )
}

pub fn close_test_position(
    world: &mut PositionWorld,
    position: Pubkey,
) {
    world
        .close_position(position)
        .expect("close_position failed");
}

pub fn open_position_signed_instruction(
    program_id: Pubkey,
    accounts: saphire::accounts::OpenPositionSigned,
    deal: DealTerms,
) -> Instruction {
    Instruction::new_with_bytes(
        program_id,
        &saphire::instruction::OpenPositionSigned { deal }.data(),
        accounts.to_account_metas(None),
    )
}

pub fn open_signed_test_position(
    world: &mut PositionWorld,
    deal: DealTerms,
) -> Pubkey {
    let position = world.open_position_signed_accounts().position;
    world
        .open_position_signed(deal)
        .expect("open_position_signed failed");
    position
}

pub fn open_position_instruction(
    program_id: Pubkey,
    accounts: saphire::accounts::OpenPosition,
    side: Side,
    notional: u64,
) -> Instruction {
    Instruction::new_with_bytes(
        program_id,
        &saphire::instruction::OpenPosition { side, notional }.data(),
        accounts.to_account_metas(None),
    )
}

pub fn open_test_position(
    world: &mut PositionWorld,
    side: Side,
    notional: u64,
) -> Pubkey {
    let position = world.open_position_accounts().position;
    world
        .open_position(side, notional)
        .expect("open_position failed");
    position
}
