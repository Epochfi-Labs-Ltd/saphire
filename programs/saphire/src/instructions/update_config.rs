use anchor_lang::prelude::*;
use crate::error::ErrorCode;
use crate::state::Config;

#[derive(Accounts)]
pub struct UpdateConfig<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,

    #[account(
        mut,
        seeds = [b"config"],
        bump = config.bump
    )]
    pub config: Account<'info, Config>
}

impl<'info> UpdateConfig<'info> {
    pub fn update_config(&mut self, protocol_fee_bps: Option<u16>, rate_ceiling: Option<u64>, paused: Option<bool>) -> Result<()> {
        require!(self.config.authority == self.admin.key(), ErrorCode::UnauthorizedAccess);
        let protocol_fee_bps = match protocol_fee_bps {
            Some(val) => {
                val
            }
            None => {
                self.config.protocol_fee_bps
            }
        };

        let rate_ceiling = match rate_ceiling {
            Some(val) => {
                val
            }
            None => {
                self.config.rate_ceiling
            }
        };
        let is_paused = match paused {
            Some(val) => {
                val
            }
            None => {
                self.config.paused
            }
        };
        require!(protocol_fee_bps > 0 && protocol_fee_bps <= 10_000, ErrorCode::InvalidParams);
        require!(rate_ceiling > 0, ErrorCode::InvalidParams);

        self.config.protocol_fee_bps = protocol_fee_bps;
        self.config.rate_ceiling = rate_ceiling;
        self.config.paused = is_paused;
        
        Ok(())
    }
}