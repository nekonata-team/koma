//! Headless E2E tests driving `koma-app` over Makepad's `--stdin-loop` protocol + UDS IPC.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

#[path = "../support/mod.rs"]
mod support;

mod harness;
mod ime;
mod palette;
mod profile;
mod sheet;
mod terminal;
mod web;
