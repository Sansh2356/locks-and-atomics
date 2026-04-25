use std::cell::UnsafeCell;
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Relaxed, Release},
};
#[allow(unused)]
use std::thread::{self, Thread};

pub struct Channel<T> {
    data: UnsafeCell<MaybeUninit<T>>,
    sent_or_not: AtomicBool,
}
// Moving the owned and exclusive access to the channel to both sender and receiver
// having the same lifetime as that of the channel passing a refrence to it defined as 'a
// so it will allow without any conditional check and extra variable to check if send function
// is being called more than once
pub struct Sender<'a, T> {
    channel: &'a Channel<T>,
    // This is only for the purpose of blocking the receiving thread untill message has been sent fromt he sender side
    // thus allowing the thread to sleep instead of wasting CPU cycles though parking thread can be spurious
    receiving_thread: std::thread::Thread,
}
impl<'a, T> Sender<'a, T> {
    pub fn send(self, message: T) {
        unsafe {
            (*self.channel.data.get()).write(message);
        }
        self.channel.sent_or_not.store(true, Release);
        // waking up the receiving thread if parked
        self.receiving_thread.unpark();
    }
}
// Currently this receiver can be sent across threads which is not right
// receiver when created shouldn't be Send
pub struct Receiver<'a, T> {
    channel: &'a Channel<T>,
    _no_send: PhantomData<*const ()>,
}
impl<'a, T> Receiver<'a, T> {
    pub fn ready_or_not(self) -> bool {
        // No need for acquire ordering as pre-call relation will already exist
        self.channel.sent_or_not.load(Relaxed)
    }
    pub fn receive(self) -> T {
        // Sleeping the current thread until value arrives from the sender side and eventually it will get unparked
        // at the sender side thus preserving its blocking status
        while !self.channel.sent_or_not.swap(true, Release) {
            thread::park();
        }
        unsafe { (*self.channel.data.get()).assume_init_read() }
    }
}
impl<T> Channel<T> {
    pub fn new() -> Self {
        Self {
            data: UnsafeCell::new(MaybeUninit::uninit()),
            sent_or_not: AtomicBool::new(false),
        }
    }
    // Defining a functional attached lifetime that will hold the move of channel to sender and receiver so until both
    // are not dropped thus freeing the mutable reference to the channel again another mutable reference to the channel
    // cannot be provided due to compile-time borrow-checker checks
    pub fn split<'a>(&'a mut self) -> (Sender<'a, T>, Receiver<'a, T>) {
        (
            Sender {
                channel: self,
                receiving_thread: thread::current(),
            },
            Receiver {
                channel: self,
                _no_send: PhantomData,
            },
        )
    }
}
// During the drop we will have to check if the value is sent already to receiver
// if yes then we will have to drop the initialized data
impl<T> Drop for Channel<T> {
    fn drop(&mut self) {
        if self.sent_or_not.load(Acquire) {
            unsafe {
                (*self.data.get()).assume_init_drop();
            }
        }
    }
}
// Sync to ensure our channel is accessible in other threads as well
unsafe impl<T> Sync for Channel<T> {}

#[test]
fn test_channel() {
    let mut channel: Channel<&str> = Channel::new();
    let (sender, receiver) = channel.split();
    thread::scope(|s| {
        s.spawn(|| {
            sender.send("hello world!");
        });
        assert_eq!(receiver.receive(), "hello world!");
    });
}
#[test]
fn test_channel_2() {
    let mut channel = Channel::new();
    thread::scope(|s| {
        let (sender, receiver) = channel.split();
        s.spawn(move || {
            sender.send("hello world!");
        });
        assert_eq!(receiver.receive(), "hello world!");
    });
}
