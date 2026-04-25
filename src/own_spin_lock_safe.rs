use std::ops::{Deref, DerefMut};
use std::{
    cell::UnsafeCell,
    sync::atomic::{
        AtomicBool,
        Ordering::{Acquire, Release},
    },
};
#[allow(unused)]
unsafe fn get_mut<T>(ptr: &UnsafeCell<T>) -> &mut T {
    unsafe { &mut *ptr.get() }
}
pub struct SpinLock<T> {
    data: UnsafeCell<T>,
    locked: AtomicBool,
}
/*
The ordering of Acquire and Release will suffice because of the proper before-run or happens-before relationship among both the
threads that will be Acquiring the lock and the one Releasing the lock thus and ordering will be maintained in the series
of execution with each execution being unique in itself
*/
unsafe impl<T> Sync for SpinLock<T> where T: Send {}
impl<T> SpinLock<T>
where
    T: Send + Sync,
{
    pub fn new(data: T) -> Self {
        SpinLock {
            data: UnsafeCell::new(data),
            locked: AtomicBool::new(false),
        }
    }
    pub fn lock(&'_ self) -> Guard<'_, T> {
        while self.locked.swap(true, Acquire) {
            std::hint::spin_loop();
        }
        // Instead of mutable pointer returning the guard which shall be dropped as soon as unlock is called thus dropping this mutable reference to inner data
        return Guard { lock: self };
    }
}
// Here the guard will hold the reference to the lock thus dropping the mutable refrence if any provided during the lock time by any of the thread
// hence via `Drop` trait the reference gets dropped and before dropping we change the state of lock back to false
// the Deref and DerefMut provides the traditional references and mutable references to `T` instead of accessing raw pointer thus abstracting the unsafe usage at the implementor
// side instead of provider side
pub struct Guard<'a, T> {
    lock: &'a SpinLock<T>,
}
impl<'a, T> Deref for Guard<'a, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { &*self.lock.data.get() }
    }
}
impl<'a, T> DerefMut for Guard<'a, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { &mut *self.lock.data.get() }
    }
}
impl<'a, T> Drop for Guard<'a, T> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Release);
    }
}

#[test]
fn testin_spin_lock() {
    use std::thread;
    let s1 = SpinLock::new(true);
    let mut guard = s1.lock();
    let mutable_ref = &mut *guard;
    assert_eq!(*mutable_ref, true);
    *mutable_ref = false;
    assert_eq!(*mutable_ref, false);

    let x = SpinLock::new(Vec::new());
    thread::scope(|s| {
        s.spawn(|| x.lock().push(1));
        s.spawn(|| {
            let mut g = x.lock();
            g.push(2);
            g.push(2);
        });
    });
    let g = x.lock();
    assert!(g.as_slice() == [1, 2, 2] || g.as_slice() == [2, 2, 1]);
}
