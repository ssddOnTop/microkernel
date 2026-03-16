mod common;

use common::*;
use mkernel_domain::capability::{CapabilityRight, ObjectRef};
use mkernel_domain::error::KernelError;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{ThreadPriority, ThreadState};
use mkernel_services::infra::{CapabilityManager, IpcSubsystem, ThreadManager};

/// Step 2.2: Cross-domain IPC — thread in domain A sends to thread in domain B.
#[test]
fn cross_domain_ipc() {
    let mut env = TestKernelEnv::new();
    let domain_a = env.create_domain(16, 100_000);
    let domain_b = env.create_domain(16, 100_000);

    let (tid_a, _) = env
        .spawn(domain_a, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_b, _) = env
        .spawn(domain_b, ThreadPriority(5), 0x3000, 0x4000, CoreId(0))
        .unwrap();

    // Thread A creates endpoint with cap.
    let (ep_id, cap_id) = env.create_endpoint(tid_a);

    // To grant to B, we need a cap with Grant right.
    // create_endpoint_with_cap gives Read+Write only, so create a grantable cap.
    let cap_grantable = env
        .cm
        .create_capability(
            tid_a,
            ObjectRef::Endpoint(ep_id),
            &[CapabilityRight::Read, CapabilityRight::Write, CapabilityRight::Grant],
        )
        .unwrap();
    let cap_b = env
        .cm
        .grant_capability(cap_grantable, tid_b)
        .unwrap();

    // Thread B blocks on receive.
    let result = env.blocking_receive(tid_b, cap_b, ep_id, CoreId(0));
    assert_eq!(result, Err(KernelError::WouldBlock));
    assert_eq!(env.tm.get_thread_state(tid_b).unwrap(), ThreadState::Blocked);

    // Thread A sends — should wake B.
    let msg = make_message(tid_a.0, ep_id.0, 99);
    env.blocking_send(tid_a, cap_id, ep_id, msg).unwrap();

    // B should be Ready and back in the scheduler.
    assert_eq!(env.tm.get_thread_state(tid_b).unwrap(), ThreadState::Ready);

    // Clean up.
    env.kill(tid_a).unwrap();
    env.kill(tid_b).unwrap();
}

/// Step 2.3: Multiple receivers woken when a message arrives.
#[test]
fn multiple_receivers_woken() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid_owner, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_r1, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(0))
        .unwrap();
    let (tid_r2, _) = env
        .spawn(domain, ThreadPriority(5), 0x5000, 0x6000, CoreId(0))
        .unwrap();
    let (tid_r3, _) = env
        .spawn(domain, ThreadPriority(5), 0x7000, 0x8000, CoreId(0))
        .unwrap();

    // Create endpoint.
    let (ep_id, cap_id) = env.create_endpoint(tid_owner);

    // All 3 receivers block.
    assert_eq!(
        env.blocking_receive(tid_r1, cap_id, ep_id, CoreId(0)),
        Err(KernelError::WouldBlock)
    );
    assert_eq!(
        env.blocking_receive(tid_r2, cap_id, ep_id, CoreId(0)),
        Err(KernelError::WouldBlock)
    );
    assert_eq!(
        env.blocking_receive(tid_r3, cap_id, ep_id, CoreId(0)),
        Err(KernelError::WouldBlock)
    );

    // Verify all are Blocked.
    assert_eq!(env.tm.get_thread_state(tid_r1).unwrap(), ThreadState::Blocked);
    assert_eq!(env.tm.get_thread_state(tid_r2).unwrap(), ThreadState::Blocked);
    assert_eq!(env.tm.get_thread_state(tid_r3).unwrap(), ThreadState::Blocked);

    // Send one message — all 3 should be woken.
    let msg = make_message(tid_owner.0, ep_id.0, 42);
    env.blocking_send(tid_owner, cap_id, ep_id, msg).unwrap();

    // All should be Ready.
    assert_eq!(env.tm.get_thread_state(tid_r1).unwrap(), ThreadState::Ready);
    assert_eq!(env.tm.get_thread_state(tid_r2).unwrap(), ThreadState::Ready);
    assert_eq!(env.tm.get_thread_state(tid_r3).unwrap(), ThreadState::Ready);

    // Only one can actually get the message (first to dequeue).
    let received = env.ipc.receive_message(ep_id).unwrap();
    assert_eq!(received.header.label, 42);

    // The other two will get WouldBlock if they try again.
    assert_eq!(env.ipc.receive_message(ep_id), Err(KernelError::WouldBlock));
}

/// Step 2.4: Revoked capability rejects send.
#[test]
fn revoked_capability_rejected() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    let (ep_id, cap_id) = env.create_endpoint(tid);

    // Send succeeds.
    let msg = make_message(tid.0, ep_id.0, 1);
    env.blocking_send(tid, cap_id, ep_id, msg).unwrap();

    // Revoke the capability.
    env.cm.revoke_capability(cap_id).unwrap();

    // Send should now fail — cap is invalid.
    let msg2 = make_message(tid.0, ep_id.0, 2);
    let result = env.blocking_send(tid, cap_id, ep_id, msg2);
    assert!(result.is_err()); // NotFound or PermissionDenied
}

/// Step 2.5: Send/receive payload fidelity — data round-trips exactly.
#[test]
fn send_receive_round_trip() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    let (ep_id, cap_id) = env.create_endpoint(tid);

    // Send with custom payload.
    let payload = b"hello microkernel";
    let msg = make_message_with_payload(tid.0, ep_id.0, 42, payload);
    env.blocking_send(tid, cap_id, ep_id, msg).unwrap();

    // Receive and verify.
    let received = env.ipc.receive_message(ep_id).unwrap();
    assert_eq!(received.header.sender, tid);
    assert_eq!(received.header.receiver, ep_id);
    assert_eq!(received.header.label, 42);
    assert_eq!(received.payload.len, payload.len());
    assert_eq!(&received.payload.data[..payload.len()], payload);
}

/// Step 2.6: Capability grant chain — Grant right required to delegate.
#[test]
fn capability_grant_chain() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid_a, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();
    let (tid_b, _) = env
        .spawn(domain, ThreadPriority(5), 0x3000, 0x4000, CoreId(0))
        .unwrap();
    let (tid_c, _) = env
        .spawn(domain, ThreadPriority(5), 0x5000, 0x6000, CoreId(0))
        .unwrap();

    // A creates endpoint with Read+Write+Grant rights.
    let ep_id = env.ipc.create_endpoint(tid_a).unwrap();
    let cap_a = env
        .cm
        .create_capability(
            tid_a,
            ObjectRef::Endpoint(ep_id),
            &[CapabilityRight::Read, CapabilityRight::Write, CapabilityRight::Grant],
        )
        .unwrap();

    // A grants to B (A has Grant right, so this succeeds).
    // grant_capability copies ALL rights from source (including Grant).
    let cap_b = env
        .cm
        .grant_capability(cap_a, tid_b)
        .unwrap();

    // B can send.
    let msg = make_message(tid_b.0, ep_id.0, 7);
    env.blocking_send(tid_b, cap_b, ep_id, msg).unwrap();

    // Now create a cap WITHOUT Grant right for testing denial.
    let cap_no_grant = env
        .cm
        .create_capability(
            tid_b,
            ObjectRef::Endpoint(ep_id),
            &[CapabilityRight::Read, CapabilityRight::Write],
        )
        .unwrap();

    // B tries to grant cap_no_grant to C — should fail because it has no Grant right.
    let result = env
        .cm
        .grant_capability(cap_no_grant, tid_c);
    assert_eq!(result, Err(KernelError::PermissionDenied));
}
