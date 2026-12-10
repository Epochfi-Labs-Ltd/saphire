//! Shared LiteSVM test fixtures for the saphire program.
#![allow(dead_code)]

pub mod accounts;
pub mod admit_trader;
pub mod clock;
pub mod fixing;
pub mod lifecycle;
pub mod margin;
pub mod market;
pub mod operator;
pub mod position;
pub mod quote;
pub mod reserve;

pub use accounts::*;
pub use admit_trader::*;
pub use margin::*;
pub use market::*;
pub use operator::*;
pub use position::*;
pub use reserve::*;

use {
    anchor_lang::{prelude::Pubkey, solana_program::instruction::Instruction, AccountDeserialize},
    litesvm::{types::TransactionResult, LiteSVM},
    solana_keypair::Keypair,
    solana_message::{Message, VersionedMessage},
    solana_signer::Signer,
    solana_transaction::versioned::VersionedTransaction,
};

/// Lamports airdropped to the default payer.
pub const PAYER_AIRDROP: u64 = 10_000_000_000;

/// A LiteSVM instance with the saphire program loaded and a funded payer.
pub struct TestContext {
    pub svm: LiteSVM,
    pub payer: Keypair,
    pub program_id: Pubkey,
}

impl TestContext {
    pub fn new() -> Self {
        let program_id = saphire::id();
        let mut svm = LiteSVM::new();
        svm.add_program(program_id, &program_bytes())
            .expect("failed to load saphire program");

        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), PAYER_AIRDROP)
            .expect("failed to airdrop to payer");

        Self {
            svm,
            payer,
            program_id,
        }
    }

    /// Signs with the payer plus `extra_signers` and sends `ixs` as one transaction.
    // `TransactionResult` is LiteSVM's type; its large Err variant is fine in tests.
    #[allow(clippy::result_large_err)]
    pub fn send(
        &mut self,
        ixs: &[Instruction],
        extra_signers: &[&Keypair],
    ) -> TransactionResult {
        let blockhash = self.svm.latest_blockhash();
        let msg = Message::new_with_blockhash(ixs, Some(&self.payer.pubkey()), &blockhash);

        let mut signers: Vec<&Keypair> = vec![&self.payer];
        signers.extend_from_slice(extra_signers);

        let tx = VersionedTransaction::try_new(VersionedMessage::Legacy(msg), &signers)
            .expect("failed to sign transaction");
        self.svm.send_transaction(tx)
    }

    /// Fetches and deserializes an Anchor account (discriminator is checked).
    pub fn fetch<T: AccountDeserialize>(
        &self,
        address: &Pubkey,
    ) -> T {
        let account = self
            .svm
            .get_account(address)
            .unwrap_or_else(|| panic!("account {address} not found"));
        T::try_deserialize(&mut account.data.as_slice())
            .unwrap_or_else(|e| panic!("failed to deserialize account {address}: {e}"))
    }
}

impl Default for TestContext {
    fn default() -> Self {
        Self::new()
    }
}

/// Reads the compiled program from `target/deploy`. Requires `cargo build-sbf` / `anchor build` first.
fn program_bytes() -> Vec<u8> {
    let path = concat!(env!("CARGO_TARGET_TMPDIR"), "/../deploy/saphire.so");
    std::fs::read(path).unwrap_or_else(|e| {
        panic!("could not read {path}: {e}. Run `cargo build-sbf` (or `anchor build`) before `cargo test`.")
    })
}
