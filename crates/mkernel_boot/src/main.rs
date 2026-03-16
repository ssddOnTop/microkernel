mod kernel;
mod logger;

use kernel::Kernel;
use logger::{KernelEvent, KernelLogger, KernelStats};
use mkernel_domain::capability::{CapabilityRight, ObjectRef};
use mkernel_domain::ipc::{EndpointId, Message, MessageHeader, MessagePayload, MAX_MESSAGE_PAYLOAD};
use mkernel_domain::memory::MemoryPermissions;
use mkernel_domain::resource::BudgetStatus;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{ThreadId, ThreadPriority};

fn main() {
    let num_cores: u32 = 2;
    let mut stats = KernelStats::default();

    // ── Boot ─────────────────────────────────────────────────────
    KernelLogger::banner(num_cores);
    let mut kernel = Kernel::new(num_cores);

    // ── Phase 1: Domain setup ────────────────────────────────────
    let domain_a = kernel.create_domain(8, 5_000).unwrap();
    KernelLogger::log(0, KernelEvent::DomainCreated {
        domain_id: domain_a.0,
        quota_us: 5_000,
        max_threads: 8,
    });
    stats.domains_created += 1;

    let domain_b = kernel.create_domain(8, 20_000).unwrap();
    KernelLogger::log(0, KernelEvent::DomainCreated {
        domain_id: domain_b.0,
        quota_us: 20_000,
        max_threads: 8,
    });
    stats.domains_created += 1;

    // ── Phase 2: Thread spawning ─────────────────────────────────
    let (t1, _) = kernel
        .spawn_thread(domain_a, ThreadPriority(5), 0x1000, 0x8000, CoreId(0))
        .unwrap();
    KernelLogger::log(0, KernelEvent::ThreadSpawned {
        thread_id: t1.0,
        domain_id: domain_a.0,
        core_id: 0,
        entry: 0x1000,
    });
    stats.threads_spawned += 1;

    let (t2, _) = kernel
        .spawn_thread(domain_a, ThreadPriority(5), 0x2000, 0x9000, CoreId(0))
        .unwrap();
    KernelLogger::log(0, KernelEvent::ThreadSpawned {
        thread_id: t2.0,
        domain_id: domain_a.0,
        core_id: 0,
        entry: 0x2000,
    });
    stats.threads_spawned += 1;

    let (t3, _) = kernel
        .spawn_thread(domain_b, ThreadPriority(10), 0x3000, 0xA000, CoreId(1))
        .unwrap();
    KernelLogger::log(0, KernelEvent::ThreadSpawned {
        thread_id: t3.0,
        domain_id: domain_b.0,
        core_id: 1,
        entry: 0x3000,
    });
    stats.threads_spawned += 1;

    // Dequeue threads to make them current on their cores.
    use mkernel_services::infra::Scheduler;
    kernel.scheduler.dequeue_next(CoreId(0)).unwrap(); // T1 is current on core 0
    kernel.scheduler.dequeue_next(CoreId(1)).unwrap(); // T3 is current on core 1

    // Set core affinity for clean throttle/unthrottle.
    use mkernel_services::infra::ThreadManager;
    kernel.thread_mgr.set_core_affinity(t1, Some(CoreId(0))).unwrap();
    kernel.thread_mgr.set_core_affinity(t2, Some(CoreId(0))).unwrap();
    kernel.thread_mgr.set_core_affinity(t3, Some(CoreId(1))).unwrap();

    // ── Phase 3: IPC setup ───────────────────────────────────────
    let (ep1, cap_owner) = kernel.create_endpoint(t1).unwrap();
    KernelLogger::log(0, KernelEvent::EndpointCreated {
        endpoint_id: ep1.0,
        owner: t1.0,
        cap_id: cap_owner.0,
    });

    // Create a grantable capability so we can grant Read to T3.
    let cap_grantable = kernel
        .create_capability(
            t1,
            ObjectRef::Endpoint(ep1),
            &[CapabilityRight::Read, CapabilityRight::Write, CapabilityRight::Grant],
        )
        .unwrap();
    let cap_t3 = kernel.grant_capability(cap_grantable, t3).unwrap();
    KernelLogger::log(0, KernelEvent::CapabilityGranted {
        cap_id: cap_t3.0,
        to_thread: t3.0,
        rights: "Read, Write, Grant",
    });

    // ── Phase 4: Blocking IPC ────────────────────────────────────
    // T3 tries to receive — no messages yet, so it blocks.
    let recv_result = kernel.receive_message(t3, cap_t3, ep1, CoreId(1));
    assert!(matches!(recv_result, Err(mkernel_domain::error::KernelError::WouldBlock)));
    KernelLogger::log(0, KernelEvent::ThreadBlocked {
        thread_id: t3.0,
        reason: "IpcReceive on endpoint 1",
    });

    // T1 sends a message — this wakes T3.
    let msg = make_message(t1, ep1, 42, b"hello");
    kernel.send_message(t1, cap_owner, ep1, msg).unwrap();
    KernelLogger::log(0, KernelEvent::MessageSent {
        endpoint_id: ep1.0,
        label: 42,
        woke_thread: Some(t3.0),
    });
    stats.messages_sent += 1;

    // T3 is now re-enqueued on core 1. Make it current again.
    kernel.scheduler.dequeue_next(CoreId(1)).unwrap();

    // ── Phase 5: Preemption tick loop ────────────────────────────
    // Run 10 ticks on core 0. Domain A has budget 5000us (= 5 ticks at 1000us/tick).
    let mut throttled = false;
    for _i in 0..10 {
        let result = kernel.tick(CoreId(0)).unwrap();
        let tick = kernel.current_tick().unwrap().0;
        stats.total_ticks += 1;

        if result.preempted {
            KernelLogger::log(tick, KernelEvent::ThreadPreempted {
                core_id: 0,
                from: result.prev_thread.unwrap().0,
                to: result.current_thread.unwrap().0,
            });
            stats.preemptions += 1;
        } else if let Some(tid) = result.current_thread {
            KernelLogger::log(tick, KernelEvent::TickContinue {
                core_id: 0,
                thread_id: tid.0,
            });
        } else {
            KernelLogger::log(tick, KernelEvent::TickIdle { core_id: 0 });
        }

        // Check budget after tick.
        if let Some((dom_id, BudgetStatus::Exceeded)) = result.budget_status {
            if !throttled {
                let usage = kernel.get_domain_usage(dom_id).unwrap();
                KernelLogger::log(tick, KernelEvent::BudgetExceeded {
                    domain_id: dom_id.0,
                    used_us: usage.cpu_used_us,
                    quota_us: 5_000,
                });
                kernel.throttle_domain(dom_id).unwrap();
                KernelLogger::log(tick, KernelEvent::DomainThrottled {
                    domain_id: dom_id.0,
                    threads_removed: &["T1", "T2"],
                });
                throttled = true;
            }
        }
    }

    // ── Phase 6: Domain B continues ──────────────────────────────
    for _i in 0..5 {
        let result = kernel.tick(CoreId(1)).unwrap();
        let tick = kernel.current_tick().unwrap().0;
        stats.total_ticks += 1;

        if let Some(tid) = result.current_thread {
            KernelLogger::log(tick, KernelEvent::TickContinue {
                core_id: 1,
                thread_id: tid.0,
            });
        } else {
            KernelLogger::log(tick, KernelEvent::TickIdle { core_id: 1 });
        }

        // Also tick core 0 — should be idle.
        let r0 = kernel.tick(CoreId(0)).unwrap();
        stats.total_ticks += 1;
        if r0.current_thread.is_none() {
            let t = kernel.current_tick().unwrap().0;
            KernelLogger::log(t, KernelEvent::TickIdle { core_id: 0 });
        }
    }

    // ── Phase 7: Unthrottle and resume ───────────────────────────
    kernel.unthrottle_domain(domain_a).unwrap();
    let tick = kernel.current_tick().unwrap().0;
    KernelLogger::log(tick, KernelEvent::DomainUnthrottled {
        domain_id: domain_a.0,
    });

    // Make a thread current on core 0 again.
    kernel.scheduler.dequeue_next(CoreId(0)).unwrap();

    // Run 3 more ticks on core 0.
    for _i in 0..3 {
        let result = kernel.tick(CoreId(0)).unwrap();
        let tick = kernel.current_tick().unwrap().0;
        stats.total_ticks += 1;

        if result.preempted {
            KernelLogger::log(tick, KernelEvent::ThreadPreempted {
                core_id: 0,
                from: result.prev_thread.unwrap().0,
                to: result.current_thread.unwrap().0,
            });
            stats.preemptions += 1;
        } else if let Some(tid) = result.current_thread {
            KernelLogger::log(tick, KernelEvent::TickContinue {
                core_id: 0,
                thread_id: tid.0,
            });
        }
    }

    // ── Phase 8: Memory demonstration ────────────────────────────
    let tick = kernel.current_tick().unwrap().0;
    let perms_rw = MemoryPermissions {
        read: true,
        write: true,
        execute: false,
    };
    let region = kernel.allocate_memory(domain_a, 8192, perms_rw).unwrap();
    KernelLogger::log(tick, KernelEvent::MemoryAllocated {
        domain_id: domain_a.0,
        virt_addr: region.virt_start.0,
        phys_addr: region.phys_start.0,
        size: region.size,
        perms: "RW",
    });
    stats.mem_allocated += 1;

    let perms_ro = MemoryPermissions {
        read: true,
        write: false,
        execute: false,
    };
    kernel
        .update_memory_permissions(region.virt_start, region.size, perms_ro)
        .unwrap();
    KernelLogger::log(tick, KernelEvent::MemoryPermissionsUpdated {
        virt_addr: region.virt_start.0,
        perms: "R-",
    });

    kernel.free_memory(region.virt_start, region.size).unwrap();
    KernelLogger::log(tick, KernelEvent::MemoryFreed {
        virt_addr: region.virt_start.0,
    });
    stats.mem_freed += 1;

    // ── Phase 9: Cleanup ─────────────────────────────────────────
    let tick = kernel.current_tick().unwrap().0;

    kernel.kill_thread(t1).unwrap();
    KernelLogger::log(tick, KernelEvent::ThreadKilled { thread_id: t1.0 });
    stats.threads_killed += 1;

    kernel.kill_thread(t2).unwrap();
    KernelLogger::log(tick, KernelEvent::ThreadKilled { thread_id: t2.0 });
    stats.threads_killed += 1;

    kernel.kill_thread(t3).unwrap();
    KernelLogger::log(tick, KernelEvent::ThreadKilled { thread_id: t3.0 });
    stats.threads_killed += 1;

    kernel.destroy_domain(domain_a).unwrap();
    KernelLogger::log(tick, KernelEvent::DomainDestroyed {
        domain_id: domain_a.0,
    });
    stats.domains_destroyed += 1;

    kernel.destroy_domain(domain_b).unwrap();
    KernelLogger::log(tick, KernelEvent::DomainDestroyed {
        domain_id: domain_b.0,
    });
    stats.domains_destroyed += 1;

    // ── Summary ──────────────────────────────────────────────────
    KernelLogger::summary(&stats);
    println!("mkernel: clean shutdown");
}

/// Create a test message with the given sender, endpoint, label, and payload.
fn make_message(sender: ThreadId, endpoint: EndpointId, label: u64, payload_bytes: &[u8]) -> Message {
    let mut data = [0u8; MAX_MESSAGE_PAYLOAD];
    let len = payload_bytes.len().min(MAX_MESSAGE_PAYLOAD);
    data[..len].copy_from_slice(&payload_bytes[..len]);
    Message {
        header: MessageHeader {
            sender,
            receiver: endpoint,
            label,
        },
        payload: MessagePayload { data, len },
    }
}
