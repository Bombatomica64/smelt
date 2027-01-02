// The arm of a union that holds another value of it in place.
//
// `type Link = [number, Link] | null` is an enum whose tuple is stored behind a
// shared pointer: a clone of a chain is one count. Rust frees such a pointer by
// dropping what it points to, inside that drop the next link, and so on: a chain
// of 200,000 links would take the whole stack. Node and CPython free it, so this
// pointer does too: from some depth on, those inside one that is being freed wait
// in a list. A level takes about 300 bytes of stack in a debug build, 500 through a
// list, however wide the tuple is: it is freed where it lies.

// @smelt:item SmeltNested when nested_arms
/// A value of a union that other values of the union hold; empty once it is taken. Its field has
/// a name: `value.0` is the first position of the tuple behind it.
#[allow(dead_code)]
#[derive(Debug, PartialEq, Eq)]
pub struct SmeltNested<T: 'static> { held: Option<::std::rc::Rc<T>> }

//~ How many of these pointers are being freed, each inside the one before, and what waits for
//~ them. Never dropped, so a value that lives until its thread ends finds it.
type SmeltNestedWaiting = ::std::mem::ManuallyDrop<Vec<::std::rc::Rc<dyn ::std::any::Any>>>;
thread_local! {
    static SMELT_NESTED_DEPTH: ::std::cell::Cell<u32> = const { ::std::cell::Cell::new(0) };
    static SMELT_NESTED_WAITING: ::std::cell::RefCell<SmeltNestedWaiting> = const { ::std::cell::RefCell::new(::std::mem::ManuallyDrop::new(Vec::new())) };
}

#[allow(dead_code)]
impl<T: 'static> SmeltNested<T> {
    #[inline]
    fn new(value: T) -> Self { Self { held: Some(::std::rc::Rc::new(value)) } }
    /// The value, moved out where nothing else holds it.
    #[inline]
    fn take(mut self) -> T where T: Clone { self.held.take().map_or_else(|| unreachable!("a nested value was taken twice"), ::std::rc::Rc::unwrap_or_clone) }
    //~ Frees the value, which nothing else holds. What is inside it is freed in place, a few
    //~ levels deep: that takes no list. Deeper than that it waits for the first one.
    fn free(&mut self) {
        let depth = SMELT_NESTED_DEPTH.get();
        if depth == 100 {
            if let Some(held) = self.held.take() { SMELT_NESTED_WAITING.with_borrow_mut(|waiting| waiting.push(held)); }
            return;
        }
        SMELT_NESTED_DEPTH.set(depth + 1);
        self.held = None;
        if depth == 0 { while let Some(next) = SMELT_NESTED_WAITING.with_borrow_mut(|waiting| waiting.pop()) { drop(next); } }
        SMELT_NESTED_DEPTH.set(depth);
    }
}
impl<T: 'static> Clone for SmeltNested<T> { #[inline] fn clone(&self) -> Self { Self { held: self.held.clone() } } }
impl<T: 'static> ::std::ops::Deref for SmeltNested<T> { type Target = T; #[inline] fn deref(&self) -> &T { self.held.as_deref().unwrap_or_else(|| unreachable!("a nested value was read after it was taken")) } }
impl<T: 'static> Drop for SmeltNested<T> {
    #[inline]
    fn drop(&mut self) { if self.held.as_ref().is_some_and(|held| ::std::rc::Rc::strong_count(held) == 1) { self.free(); } }
}

// @smelt:item-end
