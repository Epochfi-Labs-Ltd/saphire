//! Mock account fixtures: write program state directly into the SVM
//! without sending instructions.

use {
    super::TestContext,
    anchor_lang::{prelude::Pubkey, AccountSerialize, Space},
    saphire::state::Counter,
    solana_account::Account,
};

pub fn install_anchor_account<T: AccountSerialize>(
    ctx: &mut TestContext,
    address: Pubkey,
    value: &T,
    space: usize,
) {
    let mut data = Vec::with_capacity(space);
    value
        .try_serialize(&mut data)
        .expect("failed to serialize fixture account");
    assert!(
        data.len() <= space,
        "fixture account serialized to {} bytes, exceeds space {space}",
        data.len()
    );
    data.resize(space, 0);

    let account = Account {
        lamports: ctx.svm.minimum_balance_for_rent_exemption(space),
        data,
        owner: ctx.program_id,
        executable: false,
        rent_epoch: 0,
    };
    ctx.svm
        .set_account(address, account)
        .expect("failed to install fixture account");
}

#[derive(Debug, Clone)]
pub struct CounterFixture {
    pub count: u64,
    pub authority: Pubkey,
}

impl CounterFixture {
    pub const SPACE: usize = 8 + Counter::INIT_SPACE;

    pub fn new(authority: Pubkey) -> Self {
        Self {
            count: 0,
            authority,
        }
    }

    pub fn with_count(mut self, count: u64) -> Self {
        self.count = count;
        self
    }

    pub fn install(&self, ctx: &mut TestContext, address: Pubkey) {
        let counter = Counter {
            count: self.count,
            authority: self.authority,
        };
        install_anchor_account(ctx, address, &counter, Self::SPACE);
    }

    pub fn install_new(&self, ctx: &mut TestContext) -> Pubkey {
        let address = Pubkey::new_unique();
        self.install(ctx, address);
        address
    }
}
