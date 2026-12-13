use anchor_lang::prelude::*;

#[cfg(not(feature = "devnet"))]
pub fn now(_remaining_accounts: &[AccountInfo]) -> Result<i64> {
    Ok(Clock::get()?.unix_timestamp)
}

#[cfg(feature = "devnet")]
pub fn now(remaining_accounts: &[AccountInfo]) -> Result<i64> {
    let real = Clock::get()?.unix_timestamp;
    let (dev_clock, _) = Pubkey::find_program_address(&[DEV_CLOCK_SEED], &crate::ID);
    let Some(info) = remaining_accounts
        .iter()
        .find(|a| *a.key == dev_clock && !a.data_is_empty())
    else {
        return Ok(real);
    };
    require_keys_eq!(*info.owner, crate::ID);
    let data = info.try_borrow_data()?;
    let clock = DevClock::try_deserialize(&mut &data[..])?;
    real.checked_add(clock.offset_secs)
        .ok_or_else(|| error!(crate::error::ErrorCode::MathOverflow))
}

#[cfg(feature = "devnet")]
pub const DEV_CLOCK_SEED: &[u8] = b"dev_clock";

#[cfg(feature = "devnet")]
#[account]
#[derive(InitSpace)]
pub struct DevClock {
    pub offset_secs: i64,
    pub bump: u8,
}

#[cfg(feature = "devnet")]
#[derive(Accounts)]
pub struct SetClockOffset<'info> {
    #[account(mut)]
    pub admin: Signer<'info>,

    #[account(
        seeds = [b"config"],
        bump = config.bump,
        constraint = config.authority == admin.key() @ crate::error::ErrorCode::UnauthorizedAdmin,
    )]
    pub config: Account<'info, crate::state::Config>,

    #[account(
        init_if_needed,
        payer = admin,
        space = DevClock::DISCRIMINATOR.len() + DevClock::INIT_SPACE,
        seeds = [DEV_CLOCK_SEED],
        bump,
    )]
    pub dev_clock: Account<'info, DevClock>,

    pub system_program: Program<'info, System>,
}

#[cfg(feature = "devnet")]
impl<'info> SetClockOffset<'info> {
    pub fn set_clock_offset(
        &mut self,
        offset_secs: i64,
        bumps: SetClockOffsetBumps,
    ) -> Result<()> {
        self.dev_clock.set_inner(DevClock {
            offset_secs,
            bump: bumps.dev_clock,
        });
        Ok(())
    }
}
