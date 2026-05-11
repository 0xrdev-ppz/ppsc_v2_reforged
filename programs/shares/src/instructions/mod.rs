pub mod apply_deposit;
pub mod apply_withdraw;
pub mod initialize;
pub mod sync_yield;

// Glob re-export is required: Anchor's `#[program]` macro expects the
// `__client_accounts_*` and `__cpi_client_accounts_*` symbols at the crate
// root, and explicit re-exports drop them. Cross-module `handler` name
// collisions are avoided by making each `handler` `pub(crate)` in its file
// — `pub use *` only re-exports `pub` items, so `pub(crate)` handlers stay
// reachable inside the crate via the fully-qualified path
// (`instructions::apply_deposit::handler(...)`) without polluting the
// crate root.
pub use apply_deposit::*;
pub use apply_withdraw::*;
pub use initialize::*;
pub use sync_yield::*;
