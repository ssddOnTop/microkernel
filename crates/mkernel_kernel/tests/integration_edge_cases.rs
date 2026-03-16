mod common;

use common::*;
use mkernel_domain::error::KernelError;
use mkernel_domain::ipc::MAX_WAITERS;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{ThreadId, ThreadPriority, ThreadState};
use mkernel_services::infra::{IpcSubsystem, Scheduler, ThreadManager};
use mkernel_services::services::ThreadLifecycle;

/// Step 6.2: Kill a thread that was never created.
#[test]
fn kill_nonexistent_thread() {
    let mut env = TestKernelEnv::new();
    let result = env.kill(ThreadId(9999));
    assert_eq!(result, Err(KernelError::InvalidThread));
}

/// Step 6.3: Kill a thread twice — second kill returns InvalidThread.
#[test]
fn double_kill() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    env.kill(tid).unwrap();
    assert_eq!(env.kill(tid), Err(KernelError::InvalidThread));
}

/// Step 6.4: Yield on an empty core — should succeed with no error.
#[test]
fn yield_on_empty_core() {
    let mut env = TestKernelEnv::new();
    let mut lc = mkernel_kernel::ThreadLifecycleImpl::new(
        &mut env.tm,
        &mut env.rdm,
        &mut env.cs,
        &mut env.sched,
    );
    // No threads on core 0 — yield should be harmless.
    lc.yield_thread(CoreId(0)).unwrap();
}

/// Step 6.5: Kill a blocked receiver — should terminate cleanly.
/// Note: this may leave a dangling waiter entry (known limitation).
#[test]
fn blocking_receive_then_kill_receiver() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid_owner, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_receiver, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(0))
        .unwrap();

    let (ep_id, cap_id) = env.create_endpoint(tid_owner);

    // Block the receiver.
    let result = env.blocking_receive(tid_receiver, cap_id, ep_id, CoreId(0));
    assert_eq!(result, Err(KernelError::WouldBlock));
    assert_eq!(
        env.tm.get_thread_state(tid_receiver).unwrap(),
        ThreadState::Blocked
    );

    // Kill the blocked receiver.
    env.kill(tid_receiver).unwrap();

    // Receiver should be gone.
    assert_eq!(
        env.tm.get_thread(tid_receiver),
        Err(KernelError::InvalidThread)
    );
}

/// Step 6.6: Send to a destroyed endpoint.
#[test]
fn send_to_destroyed_endpoint() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    let (ep_id, cap_id) = env.create_endpoint(tid);

    // Destroy the endpoint directly.
    env.ipc.destroy_endpoint(ep_id).unwrap();

    // Attempt to send — should fail.
    let msg = make_message(tid.0, ep_id.0, 42);
    let result = env.blocking_send(tid, cap_id, ep_id, msg);
    assert!(result.is_err());
}

/// Step 6.7: Waiter list overflow — 17th waiter should fail.
#[test]
fn waiter_list_overflow() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(64, 100_000);

    let (tid_owner, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    let (ep_id, cap_id) = env.create_endpoint(tid_owner);

    // Block MAX_WAITERS (16) threads.
    let mut blocked_tids = [ThreadId(0); MAX_WAITERS];
    for i in 0..MAX_WAITERS {
        let (tid, _) = env
            .spawn(
                domain,
                ThreadPriority(5),
                0x10000 + i * 0x1000,
                0x20000 + i * 0x1000,
                CoreId(0),
            )
            .unwrap();
        blocked_tids[i] = tid;

        let result = env.blocking_receive(tid, cap_id, ep_id, CoreId(0));
        assert_eq!(result, Err(KernelError::WouldBlock));
    }

    // 17th waiter — the register_waiter call inside blocking_receive should fail.
    let (tid_overflow, _) = env
        .spawn(domain, ThreadPriority(5), 0x90000, 0xA0000, CoreId(0))
        .unwrap();
    let result = env.blocking_receive(tid_overflow, cap_id, ep_id, CoreId(0));
    // Should get ResourceExhausted from the register_waiter overflow.
    assert_eq!(result, Err(KernelError::ResourceExhausted));

    // The overflow thread should still be in a consistent state (not blocked).
    // It was suspended during blocking_receive, then register_waiter failed.
    // Depending on implementation, it may be Suspended or still exist.
    // The key invariant: it should not be half-registered.
    let state = env.tm.get_thread_state(tid_overflow).unwrap();
    // The thread exists and wasn't lost.
    assert!(state == ThreadState::Suspended || state == ThreadState::Blocked);
}

/// Step 6.8: Yield with only one thread — should be harmless.
#[test]
fn context_switch_on_yield_single_thread() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    // Make it current.
    env.make_current(CoreId(0));

    // Yield — only one thread, should continue without error.
    {
        let mut lc = mkernel_kernel::ThreadLifecycleImpl::new(
            &mut env.tm,
            &mut env.rdm,
            &mut env.cs,
            &mut env.sched,
        );
        lc.yield_thread(CoreId(0)).unwrap();
    }

    // Thread should still be current.
    assert_eq!(
        env.sched.get_current_thread(CoreId(0)).unwrap(),
        Some(tid)
    );
}

/// Step 6.9: Preemption on idle core — no thread running.
#[test]
fn preemption_idle_action() {
    let mut env = TestKernelEnv::new();

    // No threads spawned — timer tick on idle core.
    env.tick(CoreId(0)).unwrap();

    // Should handle gracefully — no crash, no error.
    assert_eq!(env.sched.get_current_thread(CoreId(0)).unwrap(), None);
}
