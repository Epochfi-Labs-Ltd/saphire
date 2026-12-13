# Toolchain

Every version is pinned in a file in the repo. This page lists them and says where each pin lives. When you bump one, change its source file and this table in the same PR.

| Tool | Version | Pinned in |
| --- | --- | --- |
| Rust | 1.97.1 (`rustfmt`, `clippy`) | `rust-toolchain.toml` |
| Solana CLI / platform-tools | 4.4.2 | `Anchor.toml` `[toolchain] solana_version`, `.github/workflows/ci.yml` `SOLANA_VERSION` |
| Anchor (CLI, `anchor-lang`, `anchor-spl`) | 1.2.2 | `Anchor.toml` `[toolchain] anchor_version`, `programs/saphire/Cargo.toml` |
| LiteSVM | `litesvm` 0.18.2, `litesvm-token` 0.18.3 | `programs/saphire/Cargo.toml` `[dev-dependencies]` |
| proptest | 1.12.0 | `crates/fra_math/Cargo.toml` |
| Rust edition | 2021 | `Cargo.toml` `[workspace.package]` |
| Node, pnpm (devnet client only) | Node 20+, pnpm; `@solana/kit` 8, Codama 1 | `clients/ts/package.json`, `clients/ts/pnpm-lock.yaml` |

Release builds set `overflow-checks = true`, `lto = "fat"`, `codegen-units = 1` (`Cargo.toml` `[profile.release]`).

## Setup

```sh
rustup toolchain install                                          # reads rust-toolchain.toml
sh -c "$(curl -sSfL https://release.anza.xyz/v4.4.2/install)"     # Solana CLI + cargo build-sbf
cargo install --git https://github.com/solana-foundation/anchor avm --force
avm install 1.2.2 && avm use 1.2.2                                # only needed for anchor build / idl / deploy
```

The tests don't need the Anchor CLI. `cargo build-sbf` builds the program and `cargo test` runs the tests (see [testing.md](testing.md)).

## Checks

CI (`.github/workflows/ci.yml`) runs these on every PR and on every push to `main`. Run the same commands locally before you push:

```sh
cargo fmt --all -- --check
cargo build-sbf
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

`rustfmt.toml` and `clippy.toml` at the repo root hold the lint and format settings. `Anchor.toml` sets `skip_local_validator = true`: there is no local validator. The TypeScript in `clients/ts` is the devnet client and scripts, not tests run by CI.

## Program id

`F9VadtDtoBZcTn3DACUYAFQMrUYFe6BJp462ssLW1VaV` (`declare_id!` in `programs/saphire/src/lib.rs`, `Anchor.toml` `[programs.localnet]`). Change both together. The devnet build (`--features devnet`) uses `2yiQybNFwRifs7H8U6Xz1j6vLybpH6UTbSFLtgCBJt81` (see [devnet.md](devnet.md)).
