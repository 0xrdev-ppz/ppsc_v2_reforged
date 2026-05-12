pub mod approve_manager;
pub mod deploy_to_adapter;
pub mod initialize;
pub mod initialize_user_velocity;
pub mod process_queue;
pub mod receive_deposit;
pub mod revoke_approval;
pub mod withdraw_to;

// Glob re-export keeps Anchor's `#[program]` macro happy with the
// `__client_accounts_*` symbols at the crate root. Handler name collisions
// are avoided by `pub(crate)` on every `handler` (same pattern as the
// shares + position-nft crates).
pub use approve_manager::*;
pub use deploy_to_adapter::*;
pub use initialize::*;
pub use initialize_user_velocity::*;
pub use process_queue::*;
pub use receive_deposit::*;
pub use revoke_approval::*;
pub use withdraw_to::*;
