use {
    crate::fixtures::{CounterFixture, TestContext},
    anchor_lang::{
        prelude::Pubkey,
        solana_program::{instruction::Instruction, system_program},
        InstructionData, ToAccountMetas,
    },
    saphire::state::Counter,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

fn initialize_ix(payer: Pubkey, counter: Pubkey) -> Instruction {
    Instruction::new_with_bytes(
        saphire::id(),
        &saphire::instruction::Initialize {}.data(),
        saphire::accounts::Initialize {
            payer,
            counter,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
    )
}

#[test]
fn initialize_creates_counter() {
    let mut ctx = TestContext::new();
    let counter = Keypair::new();

    let ix = initialize_ix(ctx.payer.pubkey(), counter.pubkey());
    let res = ctx.send(&[ix], &[&counter]);
    assert!(res.is_ok(), "initialize failed: {res:?}");

    let account = ctx
        .svm
        .get_account(&counter.pubkey())
        .expect("counter account");
    assert_eq!(account.data.len(), CounterFixture::SPACE);
    assert_eq!(account.owner, ctx.program_id);

    let state: Counter = ctx.fetch(&counter.pubkey());
    assert_eq!(state.count, 0);
    assert_eq!(state.authority, ctx.payer.pubkey());
}

#[test]
fn initialize_fails_if_counter_exists() {
    let mut ctx = TestContext::new();
    let counter = Keypair::new();
    CounterFixture::new(ctx.payer.pubkey())
        .with_count(7)
        .install(&mut ctx, counter.pubkey());

    let ix = initialize_ix(ctx.payer.pubkey(), counter.pubkey());
    let err = ctx
        .send(&[ix], &[&counter])
        .expect_err("initialize should fail on an existing counter");
    assert!(
        err.meta.logs.iter().any(|l| l.contains("already in use")),
        "unexpected failure: {:?}\nlogs: {:#?}",
        err.err,
        err.meta.logs
    );

    // Pre-existing state is untouched.
    let state: Counter = ctx.fetch(&counter.pubkey());
    assert_eq!(state.count, 7);
}

#[test]
fn counter_fixture_roundtrip() {
    let mut ctx = TestContext::new();
    let authority = Pubkey::new_unique();
    let address = CounterFixture::new(authority)
        .with_count(42)
        .install_new(&mut ctx);

    let state: Counter = ctx.fetch(&address);
    assert_eq!(state.count, 42);
    assert_eq!(state.authority, authority);
}
