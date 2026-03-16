mod common;

use common::*;
use mkernel_domain::capability::CapabilityRight;
use mkernel_domain::error::KernelError;
use mkernel_domain::resource::BudgetStatus;
use mkernel_domain::scheduling::{CoreId, TimeSlice};
use mkernel_domain::thread::{ThreadPriority, ThreadState};
use mkernel_services::infra::{CapabilityManager, IpcSubsystem, ResourceDomainManager, Scheduler, ThreadManager};

/// Step 7.2: Full simulated kernel boot and run cycle.
///
/// Exercises all 6 orchestration traits in a single end-to-end scenario:
/// 1. Initialize 2 cores, 2 domains
/// 2. Spawn threads across cores and domains
/// 3. IPC: blocking receive, send, wake
/// 4. Preemption: timer ticks cause thread rotation
/// 5. Budget enforcement: throttle exceeded domain, unthrottle
/// 6. Memory: allocate, update permissions, free
/// 7. Teardown: kill all threads, destroy all domains
#[test]
fn simulated_boot_and_run() {
    // ── Phase 1: Initialize ──
    let mut env = TestKernelEnv::new();
    env.activate_core(CoreId(1));

    let domain_a = env.create_domain(16, 5000);  // 5 ticks budget
    let domain_b = env.create_domain(16, 20000); // 20 ticks budget

    // ── Phase 2: Spawn threads ──
    // Domain A: 2 threads on core 0.
    let (tid_a1, _) = env
        .spawn(domain_a, ThreadPriority(10), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_a2, _) = env
        .spawn(domain_a, ThreadPriority(10), 0x3000, 0x4000, CoreId(0))
        .unwrap();

    // Domain B: 1 thread on core 1.
    let (tid_b1, _) = env
        .spawn(domain_b, ThreadPriority(5), 0x5000, 0x6000, CoreId(1))
        .unwrap();

    // Set affinity for clean throttle/unthrottle.
    env.tm.set_core_affinity(tid_a1, Some(CoreId(0))).unwrap();
    env.tm.set_core_affinity(tid_a2, Some(CoreId(0))).unwrap();
    env.tm.set_core_affinity(tid_b1, Some(CoreId(1))).unwrap();

    // Verify: 3 threads total, 2 in domain A, 1 in domain B.
    assert_eq!(env.rdm.get_usage(domain_a).unwrap().active_threads, 2);
    assert_eq!(env.rdm.get_usage(domain_b).unwrap().active_threads, 1);

    // ── Phase 3: IPC setup ──
    // Thread A1 creates endpoint.
    let (ep_id, cap_owner) = env.create_endpoint(tid_a1);

    // Grant Read+Write to thread B1 — need a cap with Grant right.
    let cap_grantable = env
        .cm
        .create_capability(
            tid_a1,
            mkernel_domain::capability::ObjectRef::Endpoint(ep_id),
            &[CapabilityRight::Read, CapabilityRight::Write, CapabilityRight::Grant],
        )
        .unwrap();
    let cap_b = env
        .cm
        .grant_capability(cap_grantable, tid_b1)
        .unwrap();

    // ── Phase 4: Blocking IPC ──
    // B1 blocks on receive.
    let result = env.blocking_receive(tid_b1, cap_b, ep_id, CoreId(1));
    assert_eq!(result, Err(KernelError::WouldBlock));
    assert_eq!(env.tm.get_thread_state(tid_b1).unwrap(), ThreadState::Blocked);

    // ── Phase 5: Preemption loop on core 0 ──
    env.sched.set_time_slice(CoreId(0), TimeSlice(2)).unwrap();
    env.make_current(CoreId(0)); // tid_a1 is current

    // 3 ticks: A1 runs for 2 (preempts to A2), A2 runs for 1.
    for _ in 0..3 {
        env.tick(CoreId(0)).unwrap();
    }

    // ── Phase 6: A1 sends IPC, waking B1 ──
    let msg = make_message(tid_a1.0, ep_id.0, 42);
    env.blocking_send(tid_a1, cap_owner, ep_id, msg).unwrap();
    assert_eq!(env.tm.get_thread_state(tid_b1).unwrap(), ThreadState::Ready);

    // B1 receives on core 1.
    env.make_current(CoreId(1));
    let received = env.ipc.receive_message(ep_id).unwrap();
    assert_eq!(received.header.label, 42);

    // ── Phase 7: Budget exhaustion ──
    // Continue ticking core 0 until domain A's budget is exceeded.
    // Domain A already used 3000 us from phase 5. Need 2 more ticks.
    for _ in 0..2 {
        env.tick(CoreId(0)).unwrap();
    }

    assert_eq!(
        env.rdm.check_budget(domain_a).unwrap(),
        BudgetStatus::Exceeded
    );

    // Throttle domain A.
    env.throttle_domain(domain_a).unwrap();

    // ── Phase 8: Domain B runs while A is throttled ──
    for _ in 0..2 {
        env.tick(CoreId(1)).unwrap();
    }

    // Domain B should still be within budget.
    assert_eq!(
        env.rdm.check_budget(domain_b).unwrap(),
        BudgetStatus::WithinBudget
    );

    // ── Phase 9: Unthrottle domain A ──
    env.unthrottle_domain(domain_a).unwrap();
    assert_eq!(env.rdm.get_usage(domain_a).unwrap().cpu_used_us, 0);

    // A1 and A2 should be back in core 0's queue.
    let next = env.sched.dequeue_next(CoreId(0)).unwrap();
    assert!(next == Some(tid_a1) || next == Some(tid_a2));

    // ── Phase 10: Memory demo ──
    let region = env.allocate_and_map(domain_a, 8192, rw()).unwrap();
    assert_eq!(region.size, 8192);

    env.update_permissions(region.virt_start, region.size, ro())
        .unwrap();
    env.unmap_and_free(region.virt_start, region.size).unwrap();

    // ── Phase 11: Cleanup ──
    env.kill(tid_a1).unwrap();
    env.kill(tid_a2).unwrap();
    env.kill(tid_b1).unwrap();

    // Verify full cleanup.
    assert_eq!(env.rdm.get_usage(domain_a).unwrap().active_threads, 0);
    assert_eq!(env.rdm.get_usage(domain_b).unwrap().active_threads, 0);
    assert_eq!(env.sched.dequeue_next(CoreId(0)).unwrap(), None);
    assert_eq!(env.sched.dequeue_next(CoreId(1)).unwrap(), None);
    assert_eq!(env.tm.get_thread(tid_a1), Err(KernelError::InvalidThread));
    assert_eq!(env.tm.get_thread(tid_a2), Err(KernelError::InvalidThread));
    assert_eq!(env.tm.get_thread(tid_b1), Err(KernelError::InvalidThread));

    // Destroy domains.
    env.rdm.destroy_domain(domain_a).unwrap();
    env.rdm.destroy_domain(domain_b).unwrap();
}
