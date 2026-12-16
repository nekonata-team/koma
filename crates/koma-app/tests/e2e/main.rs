//! Headless E2E tests driving `koma-app` over Makepad's `--stdin-loop` protocol + UDS IPC.

#![expect(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "E2E test suite panics directly on assertion and setup failures"
)]

#[path = "../support/mod.rs"]
mod support;

mod harness;
mod ime;
mod palette;
mod profile;
mod sheet;
mod terminal;
mod web;
