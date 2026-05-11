use anchor_lang::prelude::*;

use crate::errors::MandateError;

pub const BPS_DENOMINATOR: u16 = 10_000;
pub const MAX_LEVERAGE_BPS: u32 = 100_000; // 10x ceiling

pub const MAX_ALLOWED_ADAPTERS: usize = 16;
pub const MAX_ALLOWED_TOKENS: usize = 16;
pub const MAX_ALLOWED_BRIDGES: usize = 4;
pub const MAX_ALLOWED_SATELLITE_CHAINS: usize = 8;
pub const MAX_EXECUTION_LEVELS: usize = 16;

/// PDA seed prefix for Mandate accounts.
pub const MANDATE_SEED: &[u8] = b"mandate";

/// Decision returned by `validate_manager_withdraw`.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub enum ManagerWithdrawDecision {
    /// Manager stake stays >= minStake after the withdraw. Proceed.
    Allow,
    /// Manager stake drops below minStake. Grace period starts.
    Warn,
    /// Withdraw >= massiveWithdrawThreshold. Trigger emergency unwind.
    Unwind,
}

/// Adapter -> execution-level mapping. Level 1 = base protocol, Level 2 = distribution strategy.
/// Spec §3.7 — unwind order processes Level 2 first, then Level 1.
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, PartialEq, Eq, Debug, InitSpace)]
pub struct ExecutionLevel {
    pub adapter: Pubkey,
    pub level: u8,
}

/// Pool Party v2 — per-pool Mandate.
///
/// Immutable from Day 1 (CLAUDE.md §3 #1). No update functions exist; the
/// only state-changing instruction is `initialize`, which can be called once
/// per (pool_id) via the canonical PDA.
///
/// PDA seeds: `[MANDATE_SEED, pool_id.to_le_bytes()]`.
#[account]
#[derive(InitSpace)]
pub struct Mandate {
    /// Canonical bump for the Mandate PDA. Pinned in constraints.
    pub bump: u8,

    /// Stable pool identifier. Set at init, never changed.
    pub pool_id: u64,

    /// Authority that initialized the Mandate (typically the Factory). Recorded
    /// for accountability; NOT used for any post-init authorization.
    pub authority: Pubkey,

    /// Unix timestamp at init.
    pub initialized_at: i64,

    // ---- 18 spec fields (smart-contracts.md §3.3) ----
    #[max_len(MAX_ALLOWED_ADAPTERS)]
    pub allowed_adapters: Vec<Pubkey>,

    #[max_len(MAX_ALLOWED_TOKENS)]
    pub allowed_tokens: Vec<Pubkey>,

    /// Max % of TVL deployed to any single adapter (bps).
    pub max_single_exposure_bps: u16,

    /// Max % of TVL allocated to any single token (bps).
    pub max_allocation_per_token_bps: u16,

    /// Auto-close threshold on drawdown (bps).
    pub max_drawdown_bps: u16,

    /// Min liquid USDC ratio (bps).
    pub min_idle_ratio_bps: u16,

    pub allow_leverage: bool,

    /// Leverage cap in bps. 10_000 = 1x (no leverage). 30_000 = 3x.
    pub max_leverage_ratio_bps: u32,

    /// Manager skin-in-game (bps of TVL).
    pub manager_min_stake_bps: u16,

    /// Manager exit threshold above which an emergency unwind is triggered.
    pub massive_withdraw_threshold_bps: u16,

    /// Recompose window (seconds) before action when stake drops.
    pub grace_period_seconds: i64,

    pub max_concurrent_positions: u16,

    /// Max % of TVL bridged cross-chain (bps).
    pub cross_chain_allocation_bps: u16,

    /// Allowed CCTP destination domain IDs.
    #[max_len(MAX_ALLOWED_SATELLITE_CHAINS)]
    pub allowed_satellite_chains: Vec<u32>,

    #[max_len(MAX_ALLOWED_BRIDGES)]
    pub allowed_bridges: Vec<Pubkey>,

    /// Adapter -> unwind-priority level. Adapters not listed default to Level 1.
    #[max_len(MAX_EXECUTION_LEVELS)]
    pub execution_levels: Vec<ExecutionLevel>,

    /// Anti-hack circuit breaker (bps of TVL / 24h rolling window).
    pub withdrawal_rate_limit_bps: u16,

    /// Pubkey of an OracleConfig PDA. Defines per-token sources, sanity
    /// bounds, etc. Layout owned by the Oracle program.
    pub oracle_config: Pubkey,

    /// Reserved for future fields. Counts as raw bytes; do not interpret.
    /// Equivalent to Solidity's `uint256[50] __gap` (recommendations.md §2.7).
    pub _reserved: [u8; 256],
}

impl Mandate {
    // -----------------------------------------------------------------
    // Validation methods (smart-contracts.md §3.8)
    //
    // All view-only. Other Pool Party programs (Vault, Manager, Router)
    // load this account and call these methods directly — no CPI overhead.
    // -----------------------------------------------------------------

    /// Validate that an adapter address is whitelisted.
    pub fn validate_adapter(&self, adapter: &Pubkey) -> Result<()> {
        require!(
            self.allowed_adapters.contains(adapter),
            MandateError::AdapterDenied
        );
        Ok(())
    }

    /// Validate that a token address is whitelisted.
    pub fn validate_token(&self, token: &Pubkey) -> Result<()> {
        require!(
            self.allowed_tokens.contains(token),
            MandateError::TokenDenied
        );
        Ok(())
    }

    /// Validate that a bridge is whitelisted.
    pub fn validate_bridge(&self, bridge: &Pubkey) -> Result<()> {
        require!(
            self.allowed_bridges.contains(bridge),
            MandateError::BridgeDenied
        );
        Ok(())
    }

    /// Validate that a satellite chain (CCTP domain) is allowed.
    pub fn validate_satellite_chain(&self, domain: u32) -> Result<()> {
        require!(
            self.allowed_satellite_chains.contains(&domain),
            MandateError::SatelliteChainDenied
        );
        Ok(())
    }

    /// Validate that an allocation to a specific adapter does not exceed
    /// `max_single_exposure_bps`. `proposed_allocation_bps` is the post-
    /// trade allocation share for that adapter.
    pub fn validate_single_exposure(&self, proposed_allocation_bps: u16) -> Result<()> {
        require!(
            proposed_allocation_bps <= self.max_single_exposure_bps,
            MandateError::AllocationExceedsSingleExposure
        );
        Ok(())
    }

    /// Validate that a token allocation does not exceed
    /// `max_allocation_per_token_bps`.
    pub fn validate_token_allocation(&self, proposed_token_share_bps: u16) -> Result<()> {
        require!(
            proposed_token_share_bps <= self.max_allocation_per_token_bps,
            MandateError::AllocationExceedsTokenCap
        );
        Ok(())
    }

    /// Validate that the cross-chain allocation does not exceed
    /// `cross_chain_allocation_bps`.
    pub fn validate_cross_chain_allocation(&self, proposed_cross_chain_bps: u16) -> Result<()> {
        require!(
            proposed_cross_chain_bps <= self.cross_chain_allocation_bps,
            MandateError::AllocationExceedsCrossChain
        );
        Ok(())
    }

    /// Composite allocation validator — runs all the per-allocation rules
    /// in a single call. Caller passes the post-trade snapshot.
    pub fn validate_allocation(
        &self,
        adapter: &Pubkey,
        token: &Pubkey,
        adapter_share_bps: u16,
        token_share_bps: u16,
        cross_chain_share_bps: u16,
    ) -> Result<()> {
        self.validate_adapter(adapter)?;
        self.validate_token(token)?;
        self.validate_single_exposure(adapter_share_bps)?;
        self.validate_token_allocation(token_share_bps)?;
        self.validate_cross_chain_allocation(cross_chain_share_bps)?;
        Ok(())
    }

    /// Validate proposed leverage ratio in bps (10_000 = 1x).
    pub fn validate_leverage(&self, proposed_leverage_bps: u32) -> Result<()> {
        require!(
            proposed_leverage_bps >= BPS_DENOMINATOR as u32,
            MandateError::LeverageOutOfRange
        );
        if proposed_leverage_bps == BPS_DENOMINATOR as u32 {
            // 1x = no leverage; always permitted.
            return Ok(());
        }
        require!(self.allow_leverage, MandateError::LeverageNotAllowed);
        require!(
            proposed_leverage_bps <= self.max_leverage_ratio_bps,
            MandateError::LeverageOutOfRange
        );
        Ok(())
    }

    /// Validate current drawdown is within mandate. `current_drawdown_bps` is
    /// `(peak_nav - current_nav) * 10_000 / peak_nav`. Returns Err if breached.
    pub fn check_drawdown(&self, current_drawdown_bps: u16) -> Result<()> {
        require!(
            current_drawdown_bps <= self.max_drawdown_bps,
            MandateError::DrawdownExceeded
        );
        Ok(())
    }

    /// Validate idle ratio meets the minimum.
    pub fn check_idle_ratio(&self, current_idle_bps: u16) -> Result<()> {
        require!(
            current_idle_bps >= self.min_idle_ratio_bps,
            MandateError::BelowMinIdle
        );
        Ok(())
    }

    /// Validate concurrent-position cap.
    pub fn check_position_count(&self, current_count: u16) -> Result<()> {
        require!(
            current_count <= self.max_concurrent_positions,
            MandateError::TooManyPositions
        );
        Ok(())
    }

    /// Manager skin-in-game decision per spec §3.7.
    ///
    /// - Returns `Unwind` if `withdraw_share_bps` >= `massive_withdraw_threshold_bps`.
    /// - Returns `Warn` if post-withdraw stake < `manager_min_stake_bps`.
    /// - Returns `Allow` otherwise.
    ///
    /// `withdraw_share_bps` = withdraw amount / current manager stake (bps).
    /// `post_withdraw_stake_bps` = remaining manager stake / TVL (bps).
    pub fn validate_manager_withdraw(
        &self,
        withdraw_share_bps: u16,
        post_withdraw_stake_bps: u16,
    ) -> ManagerWithdrawDecision {
        if withdraw_share_bps >= self.massive_withdraw_threshold_bps {
            return ManagerWithdrawDecision::Unwind;
        }
        if post_withdraw_stake_bps < self.manager_min_stake_bps {
            return ManagerWithdrawDecision::Warn;
        }
        ManagerWithdrawDecision::Allow
    }

    /// Returns the unwind level for a given adapter. Defaults to 1 (base)
    /// for adapters not explicitly listed.
    pub fn execution_level_for(&self, adapter: &Pubkey) -> u8 {
        self.execution_levels
            .iter()
            .find(|e| &e.adapter == adapter)
            .map(|e| e.level)
            .unwrap_or(1)
    }
}

/// Plain-data init args. Exists so the instruction handler can validate
/// the inputs holistically before mutating state. Mirrors `Mandate` 1:1
/// minus the ledger fields (`bump`, `pool_id`, `authority`, `initialized_at`).
#[derive(AnchorSerialize, AnchorDeserialize, Clone, Debug)]
pub struct MandateInitArgs {
    pub allowed_adapters: Vec<Pubkey>,
    pub allowed_tokens: Vec<Pubkey>,
    pub max_single_exposure_bps: u16,
    pub max_allocation_per_token_bps: u16,
    pub max_drawdown_bps: u16,
    pub min_idle_ratio_bps: u16,
    pub allow_leverage: bool,
    pub max_leverage_ratio_bps: u32,
    pub manager_min_stake_bps: u16,
    pub massive_withdraw_threshold_bps: u16,
    pub grace_period_seconds: i64,
    pub max_concurrent_positions: u16,
    pub cross_chain_allocation_bps: u16,
    pub allowed_satellite_chains: Vec<u32>,
    pub allowed_bridges: Vec<Pubkey>,
    pub execution_levels: Vec<ExecutionLevel>,
    pub withdrawal_rate_limit_bps: u16,
    pub oracle_config: Pubkey,
}

impl MandateInitArgs {
    /// Holistic validation of proposed init args. Runs before any state write.
    pub fn validate(&self) -> Result<()> {
        // Whitelists must be non-empty and within bounds, no duplicates.
        require!(
            !self.allowed_adapters.is_empty() && !self.allowed_tokens.is_empty(),
            MandateError::EmptyWhitelist
        );
        require!(
            self.allowed_adapters.len() <= MAX_ALLOWED_ADAPTERS
                && self.allowed_tokens.len() <= MAX_ALLOWED_TOKENS
                && self.allowed_bridges.len() <= MAX_ALLOWED_BRIDGES
                && self.allowed_satellite_chains.len() <= MAX_ALLOWED_SATELLITE_CHAINS
                && self.execution_levels.len() <= MAX_EXECUTION_LEVELS,
            MandateError::WhitelistOverflow
        );
        check_unique_pubkeys(&self.allowed_adapters)?;
        check_unique_pubkeys(&self.allowed_tokens)?;
        check_unique_pubkeys(&self.allowed_bridges)?;
        check_unique_u32(&self.allowed_satellite_chains)?;

        // Bps fields ≤ 10_000.
        for v in [
            self.max_single_exposure_bps,
            self.max_allocation_per_token_bps,
            self.max_drawdown_bps,
            self.min_idle_ratio_bps,
            self.cross_chain_allocation_bps,
            self.withdrawal_rate_limit_bps,
        ] {
            require!(v <= BPS_DENOMINATOR, MandateError::BpsOutOfRange);
        }

        // Min-stake bps ≤ 10_000.
        require!(
            self.manager_min_stake_bps <= BPS_DENOMINATOR,
            MandateError::MinStakeInvalid
        );

        // Massive-withdraw threshold ∈ (0, 10_000].
        require!(
            self.massive_withdraw_threshold_bps > 0
                && self.massive_withdraw_threshold_bps <= BPS_DENOMINATOR,
            MandateError::MassiveWithdrawThresholdInvalid
        );

        // Leverage rules: at minimum 1x; if disallowed, cap is exactly 1x.
        require!(
            self.max_leverage_ratio_bps >= BPS_DENOMINATOR as u32
                && self.max_leverage_ratio_bps <= MAX_LEVERAGE_BPS,
            MandateError::LeverageOutOfRange
        );
        if !self.allow_leverage {
            require!(
                self.max_leverage_ratio_bps == BPS_DENOMINATOR as u32,
                MandateError::LeverageNotAllowed
            );
        }

        // Grace period strictly positive.
        require!(self.grace_period_seconds > 0, MandateError::GracePeriodInvalid);

        // Execution levels must reference whitelisted adapters; level ∈ {1, 2}.
        for entry in &self.execution_levels {
            require!(
                self.allowed_adapters.contains(&entry.adapter),
                MandateError::AdapterDenied
            );
            require!(
                entry.level == 1 || entry.level == 2,
                MandateError::BpsOutOfRange
            );
        }

        Ok(())
    }
}

fn check_unique_pubkeys(items: &[Pubkey]) -> Result<()> {
    for (i, a) in items.iter().enumerate() {
        for b in &items[i + 1..] {
            require!(a != b, MandateError::DuplicateEntry);
        }
    }
    Ok(())
}

fn check_unique_u32(items: &[u32]) -> Result<()> {
    for (i, a) in items.iter().enumerate() {
        for b in &items[i + 1..] {
            require!(a != b, MandateError::DuplicateEntry);
        }
    }
    Ok(())
}
