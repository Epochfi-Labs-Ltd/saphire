//! Mock account fixtures: write program state directly into the SVM
//! without sending instructions.

use {
    super::TestContext,
    anchor_lang::{prelude::Pubkey, AccountDeserialize, AccountSerialize},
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

pub fn update_anchor_account<T: AccountSerialize + AccountDeserialize>(
    ctx: &mut TestContext,
    address: Pubkey,
    update: impl FnOnce(&mut T),
) {
    let mut account = ctx
        .svm
        .get_account(&address)
        .unwrap_or_else(|| panic!("account {address} not found"));
    let mut value = T::try_deserialize(&mut account.data.as_slice())
        .unwrap_or_else(|e| panic!("failed to deserialize account {address}: {e}"));
    update(&mut value);
    let space = account.data.len();
    let mut data = Vec::with_capacity(space);
    value
        .try_serialize(&mut data)
        .expect("failed to serialize fixture account");
    data.resize(space, 0);
    account.data = data;
    ctx.svm
        .set_account(address, account)
        .expect("failed to update fixture account");
}
