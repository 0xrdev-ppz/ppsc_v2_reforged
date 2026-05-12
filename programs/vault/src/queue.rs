//! FIFO withdrawal queue — pure math.
//!
//! When a withdrawal can't go through immediately (rate-limit or velocity
//! breach), it lands here. `process_queue` drains it FIFO as the rate-limit
//! window rolls. Bounded capacity engages back-pressure: if the queue is
//! full, new withdrawals fail fast rather than allowing unbounded growth.
//!
//! ## Capacity choice — OPEN (plan §7.4)
//!
//! [`QUEUE_CAPACITY`] = 64. With 64 entries × ~48 bytes each ≈ 3KB account.
//! Sized for typical pool activity; tune once we have real devnet data.

// Selective imports — see rolling_window.rs for why we avoid prelude::*.
use anchor_lang::prelude::{borsh, AnchorDeserialize, AnchorSerialize, InitSpace, Pubkey};

use crate::errors::VaultError;

/// Maximum number of pending withdrawals.
///
/// Sized for SBF's 4096-byte per-function stack limit. At 16 entries × 48
/// bytes = 768 bytes for the `entries` array, the Vault's `withdraw_to`
/// and `process_queue` handlers fit under the SBF stack budget. Back-
/// pressure kicks in at 16 pending withdrawals — tune up via account
/// migration if devnet activity shows we need it.
pub const QUEUE_CAPACITY: usize = 16;

#[derive(
    AnchorSerialize,
    AnchorDeserialize,
    InitSpace,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Debug,
    Default,
)]
pub struct QueueEntry {
    pub user: Pubkey,
    pub amount: u64,
    pub queued_at: i64,
}

#[derive(AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy, Debug)]
pub struct WithdrawalQueue {
    pub entries: [QueueEntry; QUEUE_CAPACITY],
    /// Index of the next slot to read from (front of queue).
    pub head: u16,
    /// Index of the next slot to write to (back of queue).
    pub tail: u16,
    /// Number of entries currently in the queue.
    pub count: u16,
}

impl Default for WithdrawalQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl WithdrawalQueue {
    pub const fn new() -> Self {
        Self {
            entries: [QueueEntry {
                user: Pubkey::new_from_array([0u8; 32]),
                amount: 0,
                queued_at: 0,
            }; QUEUE_CAPACITY],
            head: 0,
            tail: 0,
            count: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn is_full(&self) -> bool {
        (self.count as usize) >= QUEUE_CAPACITY
    }

    pub fn len(&self) -> usize {
        self.count as usize
    }

    pub fn enqueue(
        &mut self,
        user: Pubkey,
        amount: u64,
        now: i64,
    ) -> Result<(), VaultError> {
        if amount == 0 {
            return Err(VaultError::ZeroWithdraw);
        }
        if self.is_full() {
            return Err(VaultError::QueueFull);
        }
        let idx = self.tail as usize;
        self.entries[idx] = QueueEntry { user, amount, queued_at: now };
        self.tail = ((self.tail as usize + 1) % QUEUE_CAPACITY) as u16;
        self.count = self
            .count
            .checked_add(1)
            .ok_or(VaultError::MathOverflow)?;
        Ok(())
    }

    /// Read (don't remove) the front entry. Callers use this to decide
    /// whether to dequeue based on rate-limit budget.
    pub fn peek_front(&self) -> Option<QueueEntry> {
        if self.is_empty() {
            None
        } else {
            Some(self.entries[self.head as usize])
        }
    }

    pub fn dequeue(&mut self) -> Option<QueueEntry> {
        if self.is_empty() {
            return None;
        }
        let idx = self.head as usize;
        let entry = self.entries[idx];
        // Zero the slot so it doesn't leak into peeks after wraparound.
        self.entries[idx] = QueueEntry::default();
        self.head = ((self.head as usize + 1) % QUEUE_CAPACITY) as u16;
        self.count = self.count.saturating_sub(1);
        Some(entry)
    }
}

// =====================================================================
// Tests
// =====================================================================
#[cfg(test)]
mod tests {
    use super::*;

    fn user(n: u8) -> Pubkey {
        Pubkey::new_from_array([n; 32])
    }

    #[test]
    fn new_queue_is_empty() {
        let q = WithdrawalQueue::new();
        assert!(q.is_empty());
        assert!(!q.is_full());
        assert_eq!(q.len(), 0);
        assert_eq!(q.peek_front(), None);
    }

    #[test]
    fn enqueue_then_peek_returns_entry() {
        let mut q = WithdrawalQueue::new();
        q.enqueue(user(1), 100, 1).unwrap();
        let f = q.peek_front().unwrap();
        assert_eq!(f.user, user(1));
        assert_eq!(f.amount, 100);
        assert_eq!(f.queued_at, 1);
        // peek does not remove
        assert_eq!(q.len(), 1);
    }

    #[test]
    fn enqueue_dequeue_roundtrip() {
        let mut q = WithdrawalQueue::new();
        q.enqueue(user(1), 100, 1).unwrap();
        let e = q.dequeue().unwrap();
        assert_eq!(e.user, user(1));
        assert!(q.is_empty());
    }

    #[test]
    fn fifo_ordering_preserved() {
        let mut q = WithdrawalQueue::new();
        for i in 0..5 {
            q.enqueue(user(i), 100 + i as u64, i as i64).unwrap();
        }
        for i in 0..5 {
            let e = q.dequeue().unwrap();
            assert_eq!(e.user, user(i));
            assert_eq!(e.amount, 100 + i as u64);
        }
    }

    #[test]
    fn dequeue_empty_returns_none() {
        let mut q = WithdrawalQueue::new();
        assert_eq!(q.dequeue(), None);
    }

    #[test]
    fn enqueue_until_full_then_reject() {
        let mut q = WithdrawalQueue::new();
        for i in 0..QUEUE_CAPACITY {
            q.enqueue(user((i % 256) as u8), 1, i as i64).unwrap();
        }
        assert!(q.is_full());
        let err = q.enqueue(user(99), 1, 999).unwrap_err();
        assert_eq!(err, VaultError::QueueFull);
    }

    #[test]
    fn wrap_around_when_head_passes_capacity() {
        let mut q = WithdrawalQueue::new();
        // Fill, then drain, then fill again — head/tail should wrap.
        for i in 0..QUEUE_CAPACITY {
            q.enqueue(user((i % 256) as u8), 1, i as i64).unwrap();
        }
        for _ in 0..QUEUE_CAPACITY {
            q.dequeue().unwrap();
        }
        assert!(q.is_empty());
        // Now refill and verify ordering still holds
        for i in 0..5 {
            q.enqueue(user((100 + i) as u8), 200 + i as u64, 999).unwrap();
        }
        for i in 0..5 {
            let e = q.dequeue().unwrap();
            assert_eq!(e.user, user((100 + i) as u8));
            assert_eq!(e.amount, 200 + i as u64);
        }
    }

    #[test]
    fn enqueue_zero_amount_rejected() {
        let mut q = WithdrawalQueue::new();
        let err = q.enqueue(user(1), 0, 1).unwrap_err();
        assert_eq!(err, VaultError::ZeroWithdraw);
    }

    #[test]
    fn dequeue_clears_slot() {
        let mut q = WithdrawalQueue::new();
        q.enqueue(user(1), 100, 1).unwrap();
        q.dequeue().unwrap();
        // Re-enqueue and dequeue to verify the previously-occupied slot
        // doesn't leak through peek
        q.enqueue(user(2), 200, 2).unwrap();
        let e = q.peek_front().unwrap();
        assert_eq!(e.user, user(2));
        assert_eq!(e.amount, 200);
    }
}
