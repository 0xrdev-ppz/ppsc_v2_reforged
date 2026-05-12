pub mod initialize;
pub mod return_to_vault;
pub mod simulate_yield;

// Wildcard re-exports so Anchor's `#[program]` macro can find the
// generated `__client_accounts_*` modules at `instructions::*`. The
// `handler` name appears in all three submodules — that ambiguity is
// harmless because lib.rs calls handlers via the fully-qualified
// `instructions::<module>::handler` path.
#[allow(ambiguous_glob_reexports)]
pub use initialize::*;
#[allow(ambiguous_glob_reexports)]
pub use return_to_vault::*;
#[allow(ambiguous_glob_reexports)]
pub use simulate_yield::*;
