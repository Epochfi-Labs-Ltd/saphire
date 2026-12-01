//! Mock account fixtures: write program state directly into the SVM
//! without sending instructions.

use {
    super::TestContext,
    anchor_lang::{prelude::Pubkey, AccountSerialize},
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
