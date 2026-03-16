mod common;

use common::*;
use mkernel_domain::error::KernelError;
use mkernel_domain::scheduling::{CoreId, TimeSlice};
use mkernel_domain::thread::{ThreadPriority, ThreadState};
use mkernel_services::infra::{ResourceDomainManager, Scheduler, ThreadManager};

/// Step 5.2: Independent per-core preemption.
#[test]
fn independent_core_preemption() {
    let mut env = TestKernelEnv::new();
    env.activate_core(CoreId(1));
    let domain = env.create_domain(16, 100_000);

    // 2 threads on core 0, 2 on core 1.
    let (_tid_a0, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_b0, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(0))
        .unwrap();
    let (tid_a1, _) = env
        .spawn(domain, ThreadPriority(5), 0x5000, 0x6000, CoreId(1))
        .unwrap();
    let (tid_b1, _) = env
        .spawn(domain, ThreadPriority(5), 0x7000, 0x8000, CoreId(1))
        .unwrap();

    // Set time slice to 2 on both cores.
    env.sched.set_time_slice(CoreId(0), TimeSlice(2)).unwrap();
    env.sched.set_time_slice(CoreId(1), TimeSlice(2)).unwrap();

    // Make tid_a0 current on core 0, tid_a1 current on core 1.
    env.make_current(CoreId(0));
    env.make_current(CoreId(1));

    // Tick core 0 twice — should preempt to tid_b0.
    env.tick(CoreId(0)).unwrap();
    env.tick(CoreId(0)).unwrap();

    // Core 0 should have switched, core 1 unchanged.
    assert_eq!(
        env.sched.get_current_thread(CoreId(0)).unwrap(),
        Some(tid_b0)
    );
    assert_eq!(
        env.sched.get_current_thread(CoreId(1)).unwrap(),
        Some(tid_a1)
    );

    // Now tick core 1 twice.
    env.tick(CoreId(1)).unwrap();
    env.tick(CoreId(1)).unwrap();

    // Core 1 should have switched, core 0 unchanged.
    assert_eq!(
        env.sched.get_current_thread(CoreId(1)).unwrap(),
        Some(tid_b1)
    );
    assert_eq!(
        env.sched.get_current_thread(CoreId(0)).unwrap(),
        Some(tid_b0)
    );
}

/// Step 5.3: Thread migration and execution on target core.
#[test]
fn thread_migration_and_execution() {
    let mut env = TestKernelEnv::new();
    env.activate_core(CoreId(1));
    let domain = env.create_domain(16, 100_000);

    let (tid, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    // Migrate from core 0 to core 1.
    env.sched.migrate(tid, CoreId(0), CoreId(1)).unwrap();

    // Core 0 should be empty.
    assert_eq!(env.sched.dequeue_next(CoreId(0)).unwrap(), None);

    // Core 1 should have the thread.
    assert_eq!(env.sched.dequeue_next(CoreId(1)).unwrap(), Some(tid));
}

/// Step 5.4: IPC wake respects core affinity.
#[test]
fn ipc_wake_respects_core_affinity() {
    let mut env = TestKernelEnv::new();
    env.activate_core(CoreId(1));
    let domain = env.create_domain(16, 100_000);

    let (tid_a, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_b, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(1))
        .unwrap();

    // Set B's affinity to core 1.
    env.tm.set_core_affinity(tid_b, Some(CoreId(1))).unwrap();

    // A creates endpoint.
    let (ep_id, cap_id) = env.create_endpoint(tid_a);

    // B blocks on receive.
    let result = env.blocking_receive(tid_b, cap_id, ep_id, CoreId(1));
    assert_eq!(result, Err(KernelError::WouldBlock));

    // A sends — should wake B and enqueue it on core 1 (B's affinity).
    let msg = make_message(tid_a.0, ep_id.0, 7);
    env.blocking_send(tid_a, cap_id, ep_id, msg).unwrap();

    // B should be Ready.
    assert_eq!(env.tm.get_thread_state(tid_b).unwrap(), ThreadState::Ready);

    // B should be on core 1's queue (its affinity), not core 0.
    // Drain core 0 — B should NOT be there.
    // (A might still be on core 0 though — we just check B is on core 1.)
    let c1_next = env.sched.dequeue_next(CoreId(1)).unwrap();
    assert_eq!(c1_next, Some(tid_b));
}

/// Step 5.5: Per-core budget accounting across both cores.
#[test]
fn per_core_budget_accounting() {
    let mut env = TestKernelEnv::new();
    env.activate_core(CoreId(1));
    let domain = env.create_domain(16, 5000); // 5 ticks total budget

    let (tid_c0, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_c1, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(1))
        .unwrap();

    // Set affinity for clean unthrottle later.
    env.tm.set_core_affinity(tid_c0, Some(CoreId(0))).unwrap();
    env.tm.set_core_affinity(tid_c1, Some(CoreId(1))).unwrap();

    // Make each current on their core.
    env.make_current(CoreId(0));
    env.make_current(CoreId(1));

    // Tick core 0 three times (3000 us) and core 1 two times (2000 us).
    for _ in 0..3 {
        env.tick(CoreId(0)).unwrap();
    }
    for _ in 0..2 {
        env.tick(CoreId(1)).unwrap();
    }

    // Total domain usage: 3000 + 2000 = 5000 us = budget exceeded.
    assert_eq!(env.rdm.get_usage(domain).unwrap().cpu_used_us, 5000);
    assert_eq!(
        env.rdm.check_budget(domain).unwrap(),
        mkernel_domain::resource::BudgetStatus::Exceeded
    );

    // Throttle — both cores' threads should be removed.
    env.throttle_domain(domain).unwrap();
    assert_eq!(env.sched.get_current_thread(CoreId(0)).unwrap(), None);
    assert_eq!(env.sched.get_current_thread(CoreId(1)).unwrap(), None);
}
