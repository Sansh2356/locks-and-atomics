#![allow(unused)]
use std::sync::Mutex;
use std::{
    cell::{Cell, LazyCell, OnceCell, Ref, RefCell, UnsafeCell},
    ops::{Add, Sub},
    sync::atomic::{
        self, AtomicBool, AtomicPtr,
        Ordering::{Acquire, Relaxed, Release},
    },
};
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
    pub fn locked(&self) -> &mut T {
        if self
            .locked
            .compare_exchange(false, true, Acquire, Relaxed)
            .is_ok()
        {
            return unsafe { &mut *self.data.get() };
        } else {
            panic!("")
        }
    }
    // In this case this unlock will allow the lock to again be called that is possible only when
    // earlier reference if provided by locked() had been called leading to dropping the earlier reference
    // otherwise it will violate the rust borrowship rules leading to error during runtime which we currently don't handle therefore marking this function
    // as unsafe
    pub unsafe fn unlock(&self) -> () {
        self.locked.store(false, Release);
    }
}
