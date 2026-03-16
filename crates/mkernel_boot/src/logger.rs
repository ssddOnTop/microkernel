use core::fmt;

/// Kernel event types for structured logging.
#[derive(Debug)]
#[allow(dead_code)]
pub enum KernelEvent {
    DomainCreated {
        domain_id: u64,
        quota_us: u64,
        max_threads: u32,
    },
    DomainDestroyed {
        domain_id: u64,
    },
    DomainThrottled {
        domain_id: u64,
        threads_removed: &'static [&'static str],
    },
    DomainUnthrottled {
        domain_id: u64,
    },
    ThreadSpawned {
        thread_id: u64,
        domain_id: u64,
        core_id: u32,
        entry: usize,
    },
    ThreadKilled {
        thread_id: u64,
    },
    ThreadPreempted {
        core_id: u32,
        from: u64,
        to: u64,
    },
    ThreadBlocked {
        thread_id: u64,
        reason: &'static str,
    },
    ThreadResumed {
        thread_id: u64,
    },
    TickContinue {
        core_id: u32,
        thread_id: u64,
    },
    TickIdle {
        core_id: u32,
    },
    BudgetExceeded {
        domain_id: u64,
        used_us: u64,
        quota_us: u64,
    },
    EndpointCreated {
        endpoint_id: u64,
        owner: u64,
        cap_id: u64,
    },
    CapabilityGranted {
        cap_id: u64,
        to_thread: u64,
        rights: &'static str,
    },
    MessageSent {
        endpoint_id: u64,
        label: u64,
        woke_thread: Option<u64>,
    },
    MessageReceived {
        endpoint_id: u64,
        by_thread: u64,
    },
    MemoryAllocated {
        domain_id: u64,
        virt_addr: usize,
        phys_addr: usize,
        size: usize,
        perms: &'static str,
    },
    MemoryPermissionsUpdated {
        virt_addr: usize,
        perms: &'static str,
    },
    MemoryFreed {
        virt_addr: usize,
    },
    Info {
        message: String,
    },
}

impl fmt::Display for KernelEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KernelEvent::DomainCreated { domain_id, quota_us, max_threads } => {
                write!(f, "Domain created (id={domain_id}, quota={quota_us}us, max_threads={max_threads})")
            }
            KernelEvent::DomainDestroyed { domain_id } => {
                write!(f, "Domain {domain_id} destroyed")
            }
            KernelEvent::DomainThrottled { domain_id, threads_removed } => {
                write!(f, "Domain {domain_id} throttled (removed: {})", threads_removed.join(", "))
            }
            KernelEvent::DomainUnthrottled { domain_id } => {
                write!(f, "Domain {domain_id} unthrottled (threads re-enqueued)")
            }
            KernelEvent::ThreadSpawned { thread_id, domain_id, core_id, entry } => {
                write!(f, "[core {core_id}] Thread T{thread_id} spawned (domain={domain_id}, entry={entry:#06x})")
            }
            KernelEvent::ThreadKilled { thread_id } => {
                write!(f, "Thread T{thread_id} killed")
            }
            KernelEvent::ThreadPreempted { core_id, from, to } => {
                write!(f, "[core {core_id}] Preempted: T{from} -> T{to}")
            }
            KernelEvent::ThreadBlocked { thread_id, reason } => {
                write!(f, "T{thread_id} blocked ({reason})")
            }
            KernelEvent::ThreadResumed { thread_id } => {
                write!(f, "T{thread_id} resumed")
            }
            KernelEvent::TickContinue { core_id, thread_id } => {
                write!(f, "[core {core_id}] tick: T{thread_id} continues")
            }
            KernelEvent::TickIdle { core_id } => {
                write!(f, "[core {core_id}] tick: idle")
            }
            KernelEvent::BudgetExceeded { domain_id, used_us, quota_us } => {
                write!(f, "Budget exceeded: domain {domain_id} ({used_us}/{quota_us} us)")
            }
            KernelEvent::EndpointCreated { endpoint_id, owner, cap_id } => {
                write!(f, "Endpoint E{endpoint_id} created (owner=T{owner}, cap={cap_id})")
            }
            KernelEvent::CapabilityGranted { cap_id, to_thread, rights } => {
                write!(f, "Capability granted (cap={cap_id}, to=T{to_thread}, rights=[{rights}])")
            }
            KernelEvent::MessageSent { endpoint_id, label, woke_thread } => {
                if let Some(tid) = woke_thread {
                    write!(f, "Message sent (endpoint={endpoint_id}, label={label}) -> T{tid} woken")
                } else {
                    write!(f, "Message sent (endpoint={endpoint_id}, label={label})")
                }
            }
            KernelEvent::MessageReceived { endpoint_id, by_thread } => {
                write!(f, "T{by_thread} received message from endpoint E{endpoint_id}")
            }
            KernelEvent::MemoryAllocated { domain_id, virt_addr, phys_addr, size, perms } => {
                write!(f, "Memory allocated (domain={domain_id}, virt={virt_addr:#010x}, phys={phys_addr:#010x}, size={size}, perms={perms})")
            }
            KernelEvent::MemoryPermissionsUpdated { virt_addr, perms } => {
                write!(f, "Memory permissions updated (virt={virt_addr:#010x}, perms={perms})")
            }
            KernelEvent::MemoryFreed { virt_addr } => {
                write!(f, "Memory freed (virt={virt_addr:#010x})")
            }
            KernelEvent::Info { message } => {
                write!(f, "{message}")
            }
        }
    }
}

/// Simple kernel logger that prints formatted event lines to stdout.
pub struct KernelLogger;

impl KernelLogger {
    pub fn log(tick: u64, event: KernelEvent) {
        println!("[tick {:04}] {}", tick, event);
    }

    pub fn banner(num_cores: u32) {
        println!("╔══════════════════════════════════════════════╗");
        println!("║           mkernel v0.1.0 boot                ║");
        println!("║  cores: {}  |  scheduler: RoundRobin          ║", num_cores);
        println!("║  tick_us: 1000  |  time_slice: 10 ticks      ║");
        println!("╚══════════════════════════════════════════════╝");
        println!();
    }

    pub fn summary(stats: &KernelStats) {
        println!();
        println!("══ Summary ═══════════════════════════════════");
        println!("  Total ticks:     {}", stats.total_ticks);
        println!("  Threads:         {} spawned, {} killed", stats.threads_spawned, stats.threads_killed);
        println!("  Messages:        {} sent", stats.messages_sent);
        println!("  Domains:         {} created, {} destroyed", stats.domains_created, stats.domains_destroyed);
        println!("  Memory regions:  {} allocated, {} freed", stats.mem_allocated, stats.mem_freed);
        println!("  Preemptions:     {}", stats.preemptions);
        println!();
    }
}

/// Statistics counters for the kernel demo summary.
#[derive(Default)]
pub struct KernelStats {
    pub total_ticks: u64,
    pub threads_spawned: u32,
    pub threads_killed: u32,
    pub messages_sent: u32,
    pub domains_created: u32,
    pub domains_destroyed: u32,
    pub mem_allocated: u32,
    pub mem_freed: u32,
    pub preemptions: u32,
}
