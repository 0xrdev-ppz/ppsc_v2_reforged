#![allow(unexpected_cfgs)]
#![allow(deprecated)]

//! Pool Party v2 — Mock Yield Adapter (PoC).
//!
//! A stateless wrapper around a stub yield "strategy" that simply holds
//! tokens in a PDA-owned SPL token account. The Vault deposits via a
//! direct SPL transfer (Vault PDA signs) into the adapter's vault ATA;
//! the adapter exposes `return_to_vault` (PDA-signed) and a devnet-only
//! `simulate_yield` for manual yield injection.
//!
//! Real DEX adapters (Orca / Raydium) follow the same shape but
//! substitute the underlying strategy CPI for the passive token hold.
//!
//! Per `CLAUDE.md` §3 #7, production adapters MUST be stateless — tokens
//! transit through, never rest. This PoC mock is a pragmatic stand-in
//! for a strategy program; do not promote to mainnet as-is.

use anchor_lang::prelude::*;

pub mod errors;
pub mod instructions;
pub mod state;

pub use errors::*;
pub use instructions::*;
pub use state::*;

declare_id!("GphdojNR9tGC9e71VTBNTNXw8HLL4nqkhfeRrczuWuzb");

#[program]
pub mod mock_yield_adapter {
    use super::*;

    pub fn initialize(ctx: Context<InitializeAdapter>, adapter_id: u64) -> Result<()> {
        instructions::initialize::handler(ctx, adapter_id)
    }

    pub fn return_to_vault(
        ctx: Context<ReturnToVault>,
        adapter_id: u64,
        amount: u64,
    ) -> Result<()> {
        instructions::return_to_vault::handler(ctx, adapter_id, amount)
    }

    pub fn simulate_yield(
        ctx: Context<SimulateYield>,
        adapter_id: u64,
        amount: u64,
    ) -> Result<()> {
        instructions::simulate_yield::handler(ctx, adapter_id, amount)
    }
}
