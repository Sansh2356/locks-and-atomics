use std::boxed::Box;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::atomic::fence;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Relaxed},
};

// Holding the data along with the reference counter
// both the fields will be private non accessible
struct ArcData<T> {
    // Data assoicated with the allocation of Arc type
    pub data: T,
    // Counter to all the non-mutable references to the data
    ref_cnt: AtomicUsize,
}
pub struct Arc<T> {
    // Arc in it will only contain the pointer to the original `ArcData<T>`
    // instead of *mut ptr or *const ptr we will be using NonNull<ptr> for making Option<T> as the same size as that of this
    ptr_to_data: NonNull<ArcData<T>>,
}
impl<T> Arc<T> {
    pub fn new(data: T) -> Self {
        // Allocating the initial ArcData during initialization
        let arc_data = ArcData {
            data: data,
            ref_cnt: AtomicUsize::new(1),
        };
        Self {
            ptr_to_data: NonNull::new(Box::leak(Box::from(arc_data))).unwrap(),
        }
    }
    // Providing mutable access to underlying data conditionally when the reference count is 1 
    // and no other thread is accessing the data hence the onus shifts to borrow-checker rule 
    // which prevents any other reference to exist until this `&mut T` is dropped 
    pub fn get_mut(&mut self) -> Option<&mut T> {
        let data: &ArcData<T> = unsafe { self.ptr_to_data.as_ref() };
        if data.ref_cnt.load(Relaxed) == 1 {
            // Acquire is required only when there is 1 accessor otherwise we don't care 
            // about the order of before-hand relation between thread accessing the `ArcData<T>`
            fence(Acquire);
            Some(unsafe { &mut self.ptr_to_data.as_mut().data })
        } else {
            None
        }
    }
}
impl<T> Clone for Arc<T> {
    fn clone(&self) -> Self {
        let data: &ArcData<T> = unsafe { self.ptr_to_data.as_ref() };
        data.ref_cnt.fetch_add(1, Relaxed);
        Self {
            ptr_to_data: self.ptr_to_data,
        }
    }
}
impl<T> Deref for Arc<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        let data: &ArcData<T> = unsafe { self.ptr_to_data.as_ref() };
        &data.data
    }
}
// Arc will be sent across the threads as well as accessible by thread requiring the `Send` and `Sync` to be implemented
// but only when `T` the type for which Arc is being acquired is itself satisfying the trait bounds of `Send+Sync`
unsafe impl<T> Send for Arc<T> where T: Send + Sync {}
unsafe impl<T> Sync for Arc<T> where T: Send + Sync {}
impl<T> Drop for Arc<T> {
    fn drop(&mut self) {
        let data_ref: &ArcData<T> = unsafe { self.ptr_to_data.as_ref() };
        if data_ref
            .ref_cnt
            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst)
            == 1
        {
            unsafe {
                drop(Box::from_raw(self.ptr_to_data.as_ptr()));
            }
        }
    }
}
#[test]
fn random() {
    let num: u32 = 0u32;
    let num_ptr = &num as *const u32;
    let num_ref = &num;
    let num_ref_ptr = num_ref as *const u32;
    let num_boxed = Box::from(num);
    let boxed_ptr = Box::leak(num_boxed) as *const u32;
    println!("{:?} - {:?} - {:?}", num_ptr, num_ref_ptr, boxed_ptr);
}
#[test]
fn test_arc() {
    static NUM_DROPS: AtomicUsize = AtomicUsize::new(0);
    struct DetectDrop;
    impl Drop for DetectDrop {
        fn drop(&mut self) {
            NUM_DROPS.fetch_add(1, Relaxed);
        }
    }
    // Create two Arcs sharing an object containing a string
    // and a DetectDrop, to detect when it's dropped.
    let x = Arc::new(("hello", DetectDrop));
    let y = x.clone();
    // Send x to another thread, and use it there.
    let t = std::thread::spawn(move || {
        assert_eq!(x.0, "hello");
    });
    // In parallel, y should still be usable here.
    assert_eq!(y.0, "hello");
    // Wait for the thread to finish.
    t.join().unwrap();
    // One Arc, x, should be dropped by now.
    // We still have y, so the object shouldn't have been dropped yet.
    assert_eq!(NUM_DROPS.load(Relaxed), 0);
    // Drop the remaining `Arc`.
    drop(y);
    // Now that `y` is dropped too,
    // the object should've been dropped.
    assert_eq!(NUM_DROPS.load(Relaxed), 1);
}
