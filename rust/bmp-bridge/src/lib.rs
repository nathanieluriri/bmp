//! BMP's Flutter bridge crate.
//!
//! [`api`] is the whole boundary: DTOs in, DTOs out. Audio never
//! crosses it: [`native`] hands PCM straight to and from the platform's own threads.
//! `frb_generated` is written by `flutter_rust_bridge_codegen` (see
//! `tools/frb.sh`) and is the only file in here nobody wrote by hand.
//!
//! The crate is `cdylib`/`staticlib` because that is what a Flutter app links; it
//! is also a normal `lib` so the tests in `tests/bridge.rs` and any Rust caller
//! can use the exact same entry points the UI does.

// The generated module leans on macros and a lot of `let` chains; linting it as
// first-party code only produces noise from a file nobody maintains by hand.
#[allow(
    non_camel_case_types,
    clippy::all,
    unused_imports,
    dead_code,
    unused_variables,
    missing_docs
)]
mod frb_generated;

pub mod api;
pub mod native;
