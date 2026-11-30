pub mod constants;
pub mod error;
pub mod instructions;
pub mod state;

use anchor_lang::prelude::*;

pub use instructions::*;

declare_id!("F9VadtDtoBZcTn3DACUYAFQMrUYFe6BJp462ssLW1VaV");

#[program]
pub mod saphire {
    use super::*;

    pub fn initialize(ctx: Context<Initialize>) -> Result<()> {
        initialize::handler(ctx)
    }

    pub fn init_config(
        ctx: Context<InitConfig>,
        protocol_fee_bps: u16,
        rate_ceiling: u64,
    ) -> Result<()> {
        ctx.accounts
            .init_config(protocol_fee_bps, rate_ceiling, ctx.bumps)
    }

    pub fn update_config(
        ctx: Context<UpdateConfig>,
        protocol_fee_bps: Option<u16>,
        rate_ceiling: Option<u64>,
        paused: Option<bool>,
    ) -> Result<()> {
        ctx.accounts
            .update_config(protocol_fee_bps, rate_ceiling, paused)
    }
}
