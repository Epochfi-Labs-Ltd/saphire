//! Per-instruction tests run against the compiled program in LiteSVM.

#[path = "../fixtures/mod.rs"]
mod fixtures;

mod test_admit_trader;
mod test_close_position;
mod test_create_market;
mod test_deposit_withdraw;
mod test_fund_reserve;
mod test_init_config;
mod test_init_trader_margin;
mod test_lifecycle_e2e;
mod test_market_program_lifecycle;
mod test_open_position;
mod test_open_position_signed;
mod test_operator_register_deactivate;
mod test_position_world;
mod test_publish_fixing;
mod test_publish_quote;
mod test_settle_position;
mod test_unwind_position;
mod test_update_config;
mod test_withdraw_reserve;
