//! Application-owned quotas. One shared account per selected device, one
//! private account per Arena. No accounting in the command submission path.
use super::{Arena, Result};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// VkDeviceMemory allocation bytes, including reservations in progress.
/// This is not a measurement of physical residency or total driver use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetUsage {
    pub limit_bytes: u64,
    pub reserved_bytes: u64,
}

/// Client usage. The last three fields partition client.reserved_bytes.
/// logical_bytes counts only the lengths of live application buffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaBudgetStats {
    pub client: BudgetUsage,
    pub logical_bytes: u64,
    pub live_allocation_bytes: u64,
    pub cached_bytes: u64,
    pub staging_bytes: u64,
}

struct Counter {
    limit: u64,
    used: AtomicU64,
}

impl Counter {
    fn new(limit: u64) -> Result<Self> {
        if limit == 0 {
            return Err("Vulkan budget must be positive".into());
        }
        Ok(Self {
            limit,
            used: AtomicU64::new(0),
        })
    }

    fn stats(&self) -> BudgetUsage {
        BudgetUsage {
            limit_bytes: self.limit,
            reserved_bytes: self.used.load(Ordering::Relaxed),
        }
    }

    // Only the byte count is shared, never Vulkan objects or host memory.
    fn debit(&self, bytes: u64, scope: &str) -> Result<()> {
        self.used.try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
            used.checked_add(bytes).filter(|n| *n <= self.limit)
        }).map(|_| ()).map_err(|used| format!(
            "Vulkan {scope} memory budget exceeded: requested={bytes} reserved={used} limit={}", self.limit
        ))
    }

    fn refund(&self, bytes: u64) {
        let prior = self.used.fetch_sub(bytes, Ordering::Relaxed);
        debug_assert!(prior >= bytes);
    }
}

/// Clone this account to share its limit among clients on this adapter.
/// Creating a separate account starts a separate accounting domain.
#[derive(Clone)]
pub struct DeviceBudget {
    pci: Option<String>,
    counter: Arc<Counter>,
}

impl DeviceBudget {
    /// Bind the account to one PCI function. Each arena revalidates the
    /// selected adapter. No context is opened by this constructor.
    pub fn for_pci(pci: &str, limit_bytes: u64) -> Result<Self> {
        let pin = crate::identity::canonical_pci(pci)?;
        crate::identity::require_pci(Some(&pin))?;
        Ok(Self {
            pci: Some(pin),
            counter: Arc::new(Counter::new(limit_bytes)?),
        })
    }

    /// Explicit software-only account for CPU Vulkan tests.
    pub fn software(limit_bytes: u64) -> Result<Self> {
        Ok(Self {
            pci: None,
            counter: Arc::new(Counter::new(limit_bytes)?),
        })
    }

    pub fn stats(&self) -> BudgetUsage {
        self.counter.stats()
    }

    /// Create a separately limited client. Limits overcommit no memory:
    /// each actual allocation must fit both counters at the same time.
    pub fn arena(&self, client_limit_bytes: u64) -> Result<Arena> {
        let client = self.client(client_limit_bytes)?;
        let mut arena = match &self.pci {
            Some(pin) => Arena::open(pin)?,
            None => Arena::software()?,
        };
        arena.live()?.client = Some(client);
        Ok(arena)
    }

    fn client(&self, bytes: u64) -> Result<Arc<Client>> {
        if bytes > self.counter.limit {
            return Err("Vulkan client limit exceeds device limit".into());
        }
        Ok(Arc::new(Client {
            device: self.counter.clone(),
            local: Counter::new(bytes)?,
        }))
    }
}

pub(super) struct Client {
    device: Arc<Counter>,
    local: Counter,
}

impl Client {
    pub(super) fn reserve(self: &Arc<Self>, bytes: u64) -> Result<Charge> {
        self.local.debit(bytes, "client")?;
        if let Err(e) = self.device.debit(bytes, "device") {
            self.local.refund(bytes);
            return Err(e);
        }
        Ok(Charge {
            client: self.clone(),
            bytes,
        })
    }
}

// Deliberately neither Clone nor Copy. Kept alive with the memory if the
// owning Arena has an unconfirmed submission and must retain its State.
pub(super) struct Charge {
    client: Arc<Client>,
    bytes: u64,
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.client.local.refund(self.bytes);
        self.client.device.refund(self.bytes);
    }
}

impl Arena {
    /// Inspect this client's live, cached and transient buffer allocations.
    /// Unrestricted arenas return None. This query walks the live buffers.
    pub fn budget_stats(&self) -> Option<ArenaBudgetStats> {
        let state = self.state.as_ref()?;
        let client = state.client.as_ref()?.local.stats();
        Some(ArenaBudgetStats {
            client,
            logical_bytes: state.buffers.values().map(|b| b.bytes).sum(),
            live_allocation_bytes: state.buffers.values().map(|b| b.allocation_size).sum(),
            cached_bytes: self.reuse_stats().bytes,
            staging_bytes: state.staging.as_ref().map_or(0, |b| b.allocation_size),
        })
    }

    /// Release this client's idle shared buffers and transfer staging.
    /// No other arena or active application allocation is affected.
    pub fn release_idle(&mut self) -> Result<()> {
        let state = self.live()?;
        state.cache.trim_to(0);
        state.staging = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_limits_and_device_failure_roll_back_local_charge() {
        assert!(DeviceBudget::software(0).is_err());
        let budget = DeviceBudget::software(u64::MAX).unwrap();
        assert!(budget.client(0).is_err());
        let a = budget.client(u64::MAX).unwrap();
        let b = budget.clone().client(32).unwrap();
        let charge = a.reserve(u64::MAX - 8).unwrap();
        assert!(a.reserve(9).is_err());
        assert!(b.reserve(33).is_err());
        assert!(b.reserve(9).is_err());
        assert_eq!(b.local.stats().reserved_bytes, 0);
        let last = b.reserve(8).unwrap();
        assert_eq!(budget.stats().reserved_bytes, u64::MAX);
        drop((charge, last));
        assert_eq!(budget.stats().reserved_bytes, 0);
    }

    #[test]
    fn simultaneous_clients_do_not_overcommit_or_share_separate_accounts() {
        let shared = DeviceBudget::software(1024).unwrap();
        let separate = DeviceBudget::software(1024).unwrap();
        assert!(shared.client(1025).is_err());
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let client = shared.clone().client(512).unwrap();
                std::thread::spawn(move || client.reserve(512))
            })
            .collect();
        let held: Vec<_> = threads
            .into_iter()
            .filter_map(|h| h.join().unwrap().ok())
            .collect();
        assert_eq!(held.len(), 2);
        assert_eq!(shared.stats().reserved_bytes, 1024);
        assert_eq!(separate.stats().reserved_bytes, 0);
        drop(held);
        assert_eq!(shared.stats().reserved_bytes, 0);
    }

    #[test]
    #[ignore = "requires an explicit CPU Vulkan ICD"]
    fn software_pressure_reclaims_only_local_idle_memory() -> Result<()> {
        let mut probe = Arena::software()?;
        assert!(probe.budget_stats().is_none());
        let buffer = probe.alloc(4100)?;
        let bytes = probe.live()?.buffer(buffer)?.allocation_size;
        drop(probe);
        let account = DeviceBudget::software(bytes)?;
        let mut a = account.arena(bytes)?;
        let shared = a.alloc_shared(4100)?;
        a.free(shared)?;
        assert_eq!(a.reuse_stats().bytes, bytes);
        // Local storage misses the shared cache. The first reservation
        // fails, then the idle entry is dropped and the retry succeeds.
        let local = a.alloc(4100)?;
        assert_eq!(a.reuse_stats().evicted, 1);
        assert_eq!(account.stats().reserved_bytes, bytes);
        assert!(a.read(local, 0, &mut [0; 4]).is_err());
        assert_eq!(a.budget_stats().unwrap().staging_bytes, 0);
        a.free(local)?;
        assert_eq!(account.stats().reserved_bytes, 0);
        let id = a.alloc_shared(4100)?;
        a.free(id)?;
        a.set_reuse(false)?;
        assert_eq!(account.stats().reserved_bytes, 0);
        Ok(())
    }
}
