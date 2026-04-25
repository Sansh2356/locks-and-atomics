use core::{mem::MaybeUninit, panic};
use std::{
    cell::UnsafeCell,
    sync::atomic::{
        AtomicBool,
        Ordering::{Acquire, Relaxed, Release},
    },
};
pub struct Channel<T> {
    message: UnsafeCell<MaybeUninit<T>>,
    sent_or_not: AtomicBool,
    // An additional primitive will be required in case of handling multiple send calls which
    // can cause simultaenous calls while the value is already being send
    ready_or_not: AtomicBool,
}
unsafe impl<T> Sync for Channel<T> {}
impl<T> Channel<T> {
    pub fn new() -> Self {
        Channel {
            message: UnsafeCell::new(MaybeUninit::uninit()),
            sent_or_not: AtomicBool::new(false),
            ready_or_not: AtomicBool::new(false),
        }
    }
    pub fn send(&self, value: T) {
        if self.ready_or_not.swap(true, Relaxed) {
            panic!("This should be called only once");
        }
        unsafe { (*self.message.get()).write(value) };
        self.sent_or_not.store(true, Release);
    }
    // We can keep the ordering here to be relaxed instead of Acquire or Release because pre-relation order
    // will exist that will have this ready only after send has been called and no thread-order execution is required
    pub fn is_ready(&self) -> bool {
        if self.sent_or_not.load(Relaxed) == true {
            return true;
        }
        false
    }
    // Without the conditional check the function would be unsafe because onus will be on user to check whether the data was initialized after send
    // if calling it before send and no data initialized can potentially lead to null or dangling pointer
    pub fn receive(&self) -> T {
        // if the call is made before send then the swap will pass otherwise it will fail and swap successfully otherwise it would fail the ordering
        if !self.sent_or_not.swap(false, Acquire) {
            panic!("No message available");
        }
        unsafe { (*self.message.get()).assume_init_read() }
    }
}
impl<T> Drop for Channel<T> {
    fn drop(&mut self) {
        if *self.sent_or_not.get_mut() {
            unsafe {
                (self.message.get()).drop_in_place();
            };
        }
    }
}
#[test]
fn test_channel() {
    use std::thread;
    let channel = Channel::new();
    let t = thread::current();
    thread::scope(|s| {
        s.spawn(|| {
            channel.send("hello world!");
            t.unpark();
        });
        while !channel.is_ready() {
            thread::park();
        }
        assert_eq!(channel.receive(), "hello world!");
    });
}
