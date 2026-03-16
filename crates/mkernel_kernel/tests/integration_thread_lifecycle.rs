mod common;

use common::*;
use mkernel_domain::error::KernelError;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{ThreadPriority, ThreadState};
use mkernel_services::infra::{ResourceDomainManager, Scheduler, ThreadManager};
use mkernel_services::services::ThreadLifecycle;

/// Step 1.2: Spawn two threads, IPC, preempt, kill, verify cleanup.
#[test]
fn spawn_ipc_preempt_kill() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    // Spawn two threads on core 0.
    let (tid_a, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_b, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(0))
        .unwrap();

    // Create an IPC endpoint owned by thread A.
    let (ep_id, cap_id) = env.create_endpoint(tid_a);

    // Thread B does blocking_receive (blocks because no message).
    let result = env.blocking_receive(tid_b, cap_id, ep_id, CoreId(0));
    assert_eq!(result, Err(KernelError::WouldBlock));
    assert_eq!(env.tm.get_thread_state(tid_b).unwrap(), ThreadState::Blocked);

    // Thread A sends a message — wakes thread B.
    let msg = make_message(tid_a.0, ep_id.0, 42);
    env.blocking_send(tid_a, cap_id, ep_id, msg).unwrap();
    assert_eq!(env.tm.get_thread_state(tid_b).unwrap(), ThreadState::Ready);

    // Make tid_a current and tick to trigger preemption.
    env.make_current(CoreId(0));
    env.tick(CoreId(0)).unwrap();

    // Kill both threads.
    env.kill(tid_a).unwrap();
    env.kill(tid_b).unwrap();

    // Verify cleanup.
    assert_eq!(env.rdm.get_usage(domain).unwrap().active_threads, 0);
    assert_eq!(env.sched.dequeue_next(CoreId(0)).unwrap(), None);
    assert_eq!(env.tm.get_thread(tid_a), Err(KernelError::InvalidThread));
    assert_eq!(env.tm.get_thread(tid_b), Err(KernelError::InvalidThread));
}

/// Step 1.3: Spawn 3 threads, yield, verify rotation, kill all.
#[test]
fn spawn_yield_kill() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid1, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid2, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(0))
        .unwrap();
    let (tid3, _) = env
        .spawn(domain, ThreadPriority(5), 0x5000, 0x6000, CoreId(0))
        .unwrap();

    // Make tid1 current.
    let current = env.make_current(CoreId(0));
    assert_eq!(current, Some(tid1));

    // Yield from core 0 — should rotate.
    {
        let mut lc = mkernel_kernel::ThreadLifecycleImpl::new(
            &mut env.tm,
            &mut env.rdm,
            &mut env.cs,
            &mut env.sched,
        );
        lc.yield_thread(CoreId(0)).unwrap();
    }

    // Kill all 3 threads.
    env.kill(tid1).unwrap();
    env.kill(tid2).unwrap();
    env.kill(tid3).unwrap();

    // Verify complete cleanup.
    assert_eq!(env.rdm.get_usage(domain).unwrap().active_threads, 0);
    assert_eq!(env.sched.dequeue_next(CoreId(0)).unwrap(), None);
}

/// Step 1.4: Spawn threads on different cores, verify independent tracking.
#[test]
fn spawn_on_multiple_cores() {
    let mut env = TestKernelEnv::new();
    env.activate_core(CoreId(1));
    let domain = env.create_domain(16, 100_000);

    let (tid_a, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_b, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(1))
        .unwrap();

    // Make each the current thread on their core.
    let current_0 = env.make_current(CoreId(0));
    let current_1 = env.make_current(CoreId(1));
    assert_eq!(current_0, Some(tid_a));
    assert_eq!(current_1, Some(tid_b));

    // Tick each core independently.
    env.tick(CoreId(0)).unwrap();
    env.tick(CoreId(1)).unwrap();

    // Each core should still track its own thread.
    assert_eq!(
        env.sched.get_current_thread(CoreId(0)).unwrap(),
        Some(tid_a)
    );
    assert_eq!(
        env.sched.get_current_thread(CoreId(1)).unwrap(),
        Some(tid_b)
    );

    // Kill both.
    env.kill(tid_a).unwrap();
    env.kill(tid_b).unwrap();
}

/// Step 1.5: Spawn rollback when domain is full.
#[test]
fn spawn_rollback_on_domain_full() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(1, 100_000); // max_threads = 1

    // First spawn succeeds.
    let (tid1, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    // Second spawn should fail — domain is full.
    let result = env.spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(0));
    assert!(result.is_err());

    // Verify no leaked state — domain still has exactly 1 thread.
    assert_eq!(env.rdm.get_usage(domain).unwrap().active_threads, 1);

    // The scheduler should have exactly 1 thread in queue.
    let dequeued = env.sched.dequeue_next(CoreId(0)).unwrap();
    assert_eq!(dequeued, Some(tid1));
    assert_eq!(env.sched.dequeue_next(CoreId(0)).unwrap(), None);
}

/// Step 1.6: Spawn rollback when targeting inactive core.
#[test]
fn spawn_rollback_on_inactive_core() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    // Core 3 was never activated — spawn should fail at the enqueue step.
    let result = env.spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(3));
    assert!(result.is_err());

    // Verify no leaked state — domain has 0 threads.
    assert_eq!(env.rdm.get_usage(domain).unwrap().active_threads, 0);
}
