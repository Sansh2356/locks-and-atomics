use std::boxed::Box;
use std::cell::UnsafeCell;
use std::mem::ManuallyDrop;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::atomic::fence;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

// The struct holding the data and atomics being used for tracing the references along with `WeakPtr`
pub struct ArcData<T> {
    // This type was changed from previous implementation because `WeakPtr<T>` will still be able to
    // access the `ArcData` even when there are no `Arc` references left thus we will handle by replacing `None`
    // in place of the data because the data will be dropped as soon as all the Arc providing refrence to it are Dropped
    // though the WeakPtr<T> can still exist without `T` but can't be upgrade further to `Arc` once dropped
    data: UnsafeCell<ManuallyDrop<T>>,
    // This count will refere to all the `Arc` refrences to data `T`
    arc_ref_count: AtomicUsize,
    // This count will refer to all the `WeakPtr<T>` + 1 (representing all the Arc references available) to reduce the atomic
    // operations comparison of both the counters thus optimizing the implementation of Arc
    total_ref_count: AtomicUsize,
}

pub struct Arc<T> {
    // Non-null instead of *mut T or *const T for Non-nullity
    ptr_to_data: NonNull<ArcData<T>>,
}
impl<T> Arc<T> {
    pub fn new(data: T) -> Self {
        Self {
            // Allocating over heap and raw pointer from Boxed<T>
            ptr_to_data: NonNull::from(Box::leak(Box::from(ArcData {
                arc_ref_count: AtomicUsize::new(1),
                data: UnsafeCell::new(ManuallyDrop::new(data)),
                // Initializing with an additional 1 instead of 0 representing the existence of all the Arc references held
                total_ref_count: AtomicUsize::new(1),
            }))),
        }
    }
    fn get_data(&self) -> &ArcData<T> {
        unsafe { self.ptr_to_data.as_ref() }
    }
    // Providing mutable reference to `T` iff only 1 `Arc<T>` exists and no `WeakPtr<T>` exists
    // so both the conditions must be checked for this
    pub fn get_mut(&mut self) -> Option<&mut T> {
        // Acquiring the lock by simply replacing the `usize::MAX` and at the last instance of the reference
        // we will replace it by lock_value and then will be able to block the downgrade() operation thus stopping
        // the increment of the weak_ptr references
        if self
            .get_data()
            .total_ref_count
            .compare_exchange(1, usize::MAX, Acquire, Relaxed)
            .is_err()
        {
            // if weak_ptr count is not 1 then it will be violation of borrow_checker to allow a mutable reference hence returning `None`
            return None;
        } else {
            // Checking the other count during the block obtained
            let arc_cnt = self.get_data().arc_ref_count.load(Relaxed);
            // After storing the original count we can release the lock here
            self.get_data().total_ref_count.store(1, Release);
            if arc_cnt != 1 {
                return None;
            }
            return unsafe { Some(&mut *self.get_data().data.get()) };
        }
    }
    // Downgrade will allow the ability for Arc<T> -> WeakPtr<T>
    pub fn downgrade(&self) -> WeakPtr<T> {
        let mut counter_val = self.get_data().total_ref_count.load(Relaxed);
        loop {
            // If locked condition during the `get_mut()` call we will have to wait for lock to release
            if counter_val == usize::MAX {
                // Waiting for lock release
                std::hint::spin_loop();
                // After lock is unlocked we will see original value of reference count
                counter_val = self.get_data().total_ref_count.load(Relaxed);
                continue;
            }
            // Incrementing the weak_reference counter
            self.get_data().total_ref_count.fetch_add(1, Release);
            return WeakPtr {
                ptr_to_data: self.ptr_to_data,
            };
        }
    }
}
// Arc will allow unconditional access to `T` via `Deref` though it won't be unconditional for &mut T
impl<T> Deref for Arc<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        unsafe { &*(self.get_data().data.get()) }
    }
}
// Clone for clonging the Arc refernces to `T`
impl<T> Clone for Arc<T> {
    fn clone(&self) -> Self {
        // We will have to increment the arc_ref_counter for a new reference
        // `Relaxed` ordering will work here because no prior order is required for Clone to be called in-between
        // different threads .
        self.get_data().arc_ref_count.fetch_add(1, Relaxed);
        Self {
            ptr_to_data: self.ptr_to_data,
        }
    }
}
// Drop will take care of deallocating the owned `T` in case of no `Arc` references to it exists any longer
impl<T> Drop for Arc<T> {
    fn drop(&mut self) {
        // During the drop if all the references are gone then we can de-allocate
        if self.get_data().arc_ref_count.fetch_sub(1, Release) == 1 {
            // Ordering must be maintained for pre-order relation wrt to the last arc
            // which also has to be deceremented requiring and order from the WeakPtr<T> Clone call
            fence(Acquire);
            unsafe {
                self.get_data().data.get().drop_in_place();
            }
            // We can also clear the ptr reference to WeakPtr representing all the Arc
            // pointing the same ptr as that of the ptr to ArcData<T>
            drop(WeakPtr {
                ptr_to_data: self.ptr_to_data,
            })
        }
    }
}
// Both traits required with trait-bounds for being shared across threads and
// sharing the data across threads
unsafe impl<T> Sync for Arc<T> where T: Send + Sync {}
unsafe impl<T> Send for Arc<T> where T: Send + Sync {}

// Implementing the `WeakPtr` for handling cyclic references if any cyclic references are there which will allow the dropping of
// `T` while not dropping the data referencing `WeakPtr<T>` as its member which helps in case of cyclic data-structures it will
// still maintain the access to ArcData<T> but no exclusive access to `T` will be there .
pub struct WeakPtr<T> {
    ptr_to_data: NonNull<ArcData<T>>,
}
impl<T> WeakPtr<T> {
    pub fn upgrade(&self) -> Option<Arc<T>> {
        // If there is no Arc<T> references then `T` must have been deallocated hence no upgrade possible
        if self.get_data().arc_ref_count.load(Acquire) == 0 {
            return None;
        } else {
            // Incrementing the weak_reference count and returning the WeakPtr<T> ptr to Arc<T>
            self.get_data().total_ref_count.fetch_add(1, Relaxed);
            return Some(Arc {
                ptr_to_data: self.ptr_to_data,
            });
        }
    }
    fn get_data(&self) -> &ArcData<T> {
        unsafe { &self.ptr_to_data.as_ref() }
    }
}
impl<T> Clone for WeakPtr<T> {
    fn clone(&self) -> Self {
        // Incrementing only the weak reference counter
        self.get_data().total_ref_count.fetch_add(1, Relaxed);
        Self {
            ptr_to_data: self.ptr_to_data,
        }
    }
}
impl<T> Drop for WeakPtr<T> {
    fn drop(&mut self) {
        // decrementing the weak_reference count
        if self.get_data().total_ref_count.fetch_sub(1, Release) == 1 {
            // At last call the drop from the Arc will also reduce the counter so `Acquire`
            // order at last call
            fence(Acquire);
            drop(unsafe { Box::from(self.ptr_to_data.as_ref()) });
        }
    }
}
// For `WeakPtr<T>` also trait bounds for sending and accessing across threads must be satisfied
unsafe impl<T> Sync for WeakPtr<T> where T: Send + Sync {}
unsafe impl<T> Send for WeakPtr<T> where T: Send + Sync {}

#[test]
fn test() {
    static NUM_DROPS: AtomicUsize = AtomicUsize::new(0);
    struct DetectDrop;
    impl Drop for DetectDrop {
        fn drop(&mut self) {
            NUM_DROPS.fetch_add(1, Relaxed);
        }
    }
    // Create an Arc with two weak pointers.
    let x = Arc::new(("hello", DetectDrop));
    let y = Arc::downgrade(&x);
    let z = Arc::downgrade(&x);
    let t = std::thread::spawn(move || {
        // Weak pointer should be upgradable at this point.
        let y = y.upgrade().unwrap();
        assert_eq!(y.0, "hello");
    });
    assert_eq!(x.0, "hello");
    t.join().unwrap();
    // The data shouldn't be dropped yet,
    // and the weak pointer should be upgradable.
    assert_eq!(NUM_DROPS.load(Relaxed), 0);
    assert!(z.upgrade().is_some());
    drop(x);
    // Now, the data should be dropped, and the
    // weak pointer should no longer be upgradable.
    assert_eq!(NUM_DROPS.load(Relaxed), 1);
    assert!(z.upgrade().is_none());
}
