use anchor_lang::prelude::*;

pub fn now(_remaining_accounts: &[AccountInfo]) -> Result<i64> {
    Ok(Clock::get()?.unix_timestamp)
}
