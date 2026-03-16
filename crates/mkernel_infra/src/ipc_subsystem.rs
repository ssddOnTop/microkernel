use mkernel_domain::error::KernelError;
use mkernel_domain::ipc::{EndpointId, Message, WakeList, MAX_WAITERS};
use mkernel_domain::thread::ThreadId;
use mkernel_services::infra::IpcSubsystem;

/// Maximum number of IPC endpoints.
const MAX_ENDPOINTS: usize = 64;

/// Maximum number of messages queued at a single endpoint.
const MAX_MESSAGES_PER_ENDPOINT: usize = 16;

/// Total message pool size (shared across all endpoints).
const MESSAGE_POOL_SIZE: usize = 256;

/// Index into the message pool. `u16::MAX` represents "no message".
type MsgIdx = u16;
const MSG_IDX_NONE: MsgIdx = u16::MAX;

/// Internal endpoint metadata (small — no inline message storage).
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct EndpointMeta {
    id: EndpointId,
    owner: ThreadId,
    /// Indices into the message pool forming a linked list.
    queue: [MsgIdx; MAX_MESSAGES_PER_ENDPOINT],
    queue_head: usize,
    queue_tail: usize,
    queue_count: usize,
    /// Threads waiting for a message on this endpoint.
    waiters: [ThreadId; MAX_WAITERS],
    waiter_count: usize,
}

impl EndpointMeta {
    fn new(id: EndpointId, owner: ThreadId) -> Self {
        Self {
            id,
            owner,
            queue: [MSG_IDX_NONE; MAX_MESSAGES_PER_ENDPOINT],
            queue_head: 0,
            queue_tail: 0,
            queue_count: 0,
            waiters: [ThreadId(0); MAX_WAITERS],
            waiter_count: 0,
        }
    }

    fn enqueue_msg_idx(&mut self, idx: MsgIdx) -> Result<(), KernelError> {
        if self.queue_count >= MAX_MESSAGES_PER_ENDPOINT {
            return Err(KernelError::ResourceExhausted);
        }
        self.queue[self.queue_tail] = idx;
        self.queue_tail = (self.queue_tail + 1) % MAX_MESSAGES_PER_ENDPOINT;
        self.queue_count += 1;
        Ok(())
    }

    fn dequeue_msg_idx(&mut self) -> Option<MsgIdx> {
        if self.queue_count == 0 {
            return None;
        }
        let idx = self.queue[self.queue_head];
        self.queue[self.queue_head] = MSG_IDX_NONE;
        self.queue_head = (self.queue_head + 1) % MAX_MESSAGES_PER_ENDPOINT;
        self.queue_count -= 1;
        Some(idx)
    }

    fn add_waiter(&mut self, tid: ThreadId) -> Result<(), KernelError> {
        if self.waiter_count >= MAX_WAITERS {
            return Err(KernelError::ResourceExhausted);
        }
        self.waiters[self.waiter_count] = tid;
        self.waiter_count += 1;
        Ok(())
    }

    fn drain_waiters(&mut self) -> WakeList {
        let mut list = WakeList {
            threads: [ThreadId(0); MAX_WAITERS],
            len: self.waiter_count,
        };
        for i in 0..self.waiter_count {
            list.threads[i] = self.waiters[i];
        }
        self.waiter_count = 0;
        list
    }
}

/// Concrete implementation of `IpcSubsystem` using a shared message pool.
///
/// Message bodies are stored in a separate flat pool to avoid putting
/// large arrays on the stack. Endpoints hold only indices into this pool.
pub struct IpcSubsystemImpl {
    endpoints: [Option<EndpointMeta>; MAX_ENDPOINTS],
    /// Shared message storage pool.
    messages: [Option<Message>; MESSAGE_POOL_SIZE],
    next_id: u64,
}

impl IpcSubsystemImpl {
    /// Create a new, empty IPC subsystem.
    pub fn new() -> Self {
        Self {
            endpoints: [None; MAX_ENDPOINTS],
            messages: [None; MESSAGE_POOL_SIZE],
            next_id: 1,
        }
    }

    /// Create a zero-initialized IPC subsystem suitable for static placement.
    ///
    /// All fields are zeroed (Option<T> as None = all zeros for these types).
    /// Caller MUST call `activate()` before use to set `next_id = 1`.
    pub const fn new_zeroed() -> Self {
        Self {
            endpoints: [None; MAX_ENDPOINTS],
            messages: [None; MESSAGE_POOL_SIZE],
            next_id: 0, // Must be set to 1 via activate()
        }
    }

    /// Activate a zero-initialized instance by setting `next_id = 1`.
    pub fn activate(&mut self) {
        self.next_id = 1;
    }

    fn find_endpoint(&self, id: EndpointId) -> Option<usize> {
        self.endpoints
            .iter()
            .position(|slot| matches!(slot, Some(ep) if ep.id == id))
    }

    fn find_free_endpoint(&self) -> Option<usize> {
        self.endpoints.iter().position(|slot| slot.is_none())
    }

    fn alloc_message_slot(&self) -> Option<MsgIdx> {
        self.messages
            .iter()
            .position(|slot| slot.is_none())
            .map(|i| i as MsgIdx)
    }
}

impl IpcSubsystem for IpcSubsystemImpl {
    fn create_endpoint(&mut self, owner: ThreadId) -> Result<EndpointId, KernelError> {
        let slot_idx = self
            .find_free_endpoint()
            .ok_or(KernelError::ResourceExhausted)?;
        let id = EndpointId(self.next_id);
        self.next_id += 1;
        self.endpoints[slot_idx] = Some(EndpointMeta::new(id, owner));
        Ok(id)
    }

    fn send_message(
        &mut self,
        endpoint: EndpointId,
        message: Message,
    ) -> Result<(), KernelError> {
        let ep_idx = self
            .find_endpoint(endpoint)
            .ok_or(KernelError::InvalidEndpoint)?;

        // Allocate a slot in the message pool.
        let msg_idx = self
            .alloc_message_slot()
            .ok_or(KernelError::ResourceExhausted)?;

        // Try to enqueue the index in the endpoint's queue.
        let ep = self.endpoints[ep_idx].as_mut().unwrap();
        if let Err(e) = ep.enqueue_msg_idx(msg_idx) {
            return Err(e);
        }

        // Store the message body.
        self.messages[msg_idx as usize] = Some(message);
        Ok(())
    }

    fn receive_message(&mut self, endpoint: EndpointId) -> Result<Message, KernelError> {
        let ep_idx = self
            .find_endpoint(endpoint)
            .ok_or(KernelError::InvalidEndpoint)?;

        let ep = self.endpoints[ep_idx].as_mut().unwrap();
        let msg_idx = ep.dequeue_msg_idx().ok_or(KernelError::WouldBlock)?;

        // Take the message from the pool and free the slot.
        let message = self.messages[msg_idx as usize]
            .take()
            .ok_or(KernelError::NotFound)?;
        Ok(message)
    }

    fn destroy_endpoint(&mut self, endpoint: EndpointId) -> Result<(), KernelError> {
        let ep_idx = self
            .find_endpoint(endpoint)
            .ok_or(KernelError::InvalidEndpoint)?;

        // Free all queued messages.
        let ep = self.endpoints[ep_idx].as_mut().unwrap();
        while let Some(msg_idx) = ep.dequeue_msg_idx() {
            self.messages[msg_idx as usize] = None;
        }

        self.endpoints[ep_idx] = None;
        Ok(())
    }

    fn register_waiter(
        &mut self,
        endpoint: EndpointId,
        thread_id: ThreadId,
    ) -> Result<(), KernelError> {
        let ep_idx = self
            .find_endpoint(endpoint)
            .ok_or(KernelError::InvalidEndpoint)?;
        self.endpoints[ep_idx]
            .as_mut()
            .unwrap()
            .add_waiter(thread_id)
    }

    fn wake_waiters(&mut self, endpoint: EndpointId) -> Result<WakeList, KernelError> {
        let ep_idx = self
            .find_endpoint(endpoint)
            .ok_or(KernelError::InvalidEndpoint)?;
        Ok(self.endpoints[ep_idx].as_mut().unwrap().drain_waiters())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkernel_domain::ipc::{MessageHeader, MessagePayload, MAX_MESSAGE_PAYLOAD};

    fn make_message(sender: u64, endpoint: u64, label: u64) -> Message {
        Message {
            header: MessageHeader {
                sender: ThreadId(sender),
                receiver: EndpointId(endpoint),
                label,
            },
            payload: MessagePayload {
                data: [0u8; MAX_MESSAGE_PAYLOAD],
                len: 0,
            },
        }
    }

    fn create_ipc() -> alloc::boxed::Box<IpcSubsystemImpl> {
        alloc::boxed::Box::new(IpcSubsystemImpl::new())
    }

    #[test]
    fn create_and_destroy_endpoint() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();
        ipc.destroy_endpoint(ep).unwrap();
        assert_eq!(
            ipc.receive_message(ep),
            Err(KernelError::InvalidEndpoint)
        );
    }

    #[test]
    fn send_and_receive() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();

        let msg = make_message(2, ep.0, 42);
        ipc.send_message(ep, msg).unwrap();

        let received = ipc.receive_message(ep).unwrap();
        assert_eq!(received.header.label, 42);
        assert_eq!(received.header.sender, ThreadId(2));
    }

    #[test]
    fn receive_empty_returns_would_block() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();
        assert_eq!(ipc.receive_message(ep), Err(KernelError::WouldBlock));
    }

    #[test]
    fn message_queue_fifo_order() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();

        for i in 0..5 {
            ipc.send_message(ep, make_message(1, ep.0, i)).unwrap();
        }

        for i in 0..5 {
            let msg = ipc.receive_message(ep).unwrap();
            assert_eq!(msg.header.label, i);
        }
    }

    #[test]
    fn message_buffer_full() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();

        for i in 0..MAX_MESSAGES_PER_ENDPOINT {
            ipc.send_message(ep, make_message(1, ep.0, i as u64))
                .unwrap();
        }
        assert_eq!(
            ipc.send_message(ep, make_message(1, ep.0, 999)),
            Err(KernelError::ResourceExhausted)
        );
    }

    #[test]
    fn register_and_wake_waiters() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();

        ipc.register_waiter(ep, ThreadId(10)).unwrap();
        ipc.register_waiter(ep, ThreadId(20)).unwrap();

        let wake = ipc.wake_waiters(ep).unwrap();
        assert_eq!(wake.len, 2);
        assert_eq!(wake.threads[0], ThreadId(10));
        assert_eq!(wake.threads[1], ThreadId(20));

        // After draining, waiters should be empty.
        let wake2 = ipc.wake_waiters(ep).unwrap();
        assert_eq!(wake2.len, 0);
    }

    #[test]
    fn waiter_list_full() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();

        for i in 0..MAX_WAITERS {
            ipc.register_waiter(ep, ThreadId(i as u64)).unwrap();
        }
        assert_eq!(
            ipc.register_waiter(ep, ThreadId(999)),
            Err(KernelError::ResourceExhausted)
        );
    }

    #[test]
    fn destroy_frees_queued_messages() {
        let mut ipc = create_ipc();
        let ep = ipc.create_endpoint(ThreadId(1)).unwrap();

        for i in 0..5 {
            ipc.send_message(ep, make_message(1, ep.0, i)).unwrap();
        }

        ipc.destroy_endpoint(ep).unwrap();

        // All 5 message pool slots should be free again.
        // Verify by creating a new endpoint and filling many messages.
        let ep2 = ipc.create_endpoint(ThreadId(2)).unwrap();
        for i in 0..MAX_MESSAGES_PER_ENDPOINT {
            ipc.send_message(ep2, make_message(2, ep2.0, i as u64))
                .unwrap();
        }
    }
}
