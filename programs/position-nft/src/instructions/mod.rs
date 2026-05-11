pub mod burn_position;
pub mod collect_yield;
pub mod decrement_position;
pub mod increment_position;
pub mod initialize_position;

// Glob re-export is required: Anchor's `#[program]` macro expects the
// `__client_accounts_*` and `__cpi_client_accounts_*` symbols at the crate
// root, and explicit re-exports drop them. Cross-module `handler` name
// collisions are avoided by making each `handler` `pub(crate)` in its
// file — `pub use *` only re-exports `pub` items.
pub use burn_position::*;
pub use collect_yield::*;
pub use decrement_position::*;
pub use increment_position::*;
pub use initialize_position::*;
