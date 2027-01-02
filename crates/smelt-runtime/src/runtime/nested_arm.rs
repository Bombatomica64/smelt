// The arm of a union that holds another value of it in place.
//
// `type Link = [number, Link] | null` is an enum whose tuple is stored behind a
// shared pointer: a clone of a chain is one count. Rust frees such a pointer by
// dropping what it points to, inside that drop the next link, and so on: a chain
// of 200,000 links would take the whole stack. Node and CPython free it, so this
// pointer does too: while one is being freed, those inside it wait in a list.

// @smelt:item SmeltNested when nested_arms
/// A value of a union that other values of the union hold; empty once it is taken. Its field has
/// a name: `value.0` is the first position of the tuple behind it.
#[allow(dead_code)]
#[derive(Debug, PartialEq)]
pub struct SmeltNested<T: 'static> { held: Option<::std::rc::Rc<T>> }

//~ Whether a pointer is being freed, and what waits for it. Never dropped, so a
//~ value that lives until its thread ends finds it.
type SmeltNestedWaiting = (bool, ::std::mem::ManuallyDrop<Vec<::std::rc::Rc<dyn ::std::any::Any>>>);
thread_local! { static SMELT_NESTED_WAITING: ::std::cell::RefCell<SmeltNestedWaiting> = const { ::std::cell::RefCell::new((false, ::std::mem::ManuallyDrop::new(Vec::new()))) }; }

#[allow(dead_code)]
impl<T: 'static> SmeltNested<T> {
    fn new(value: T) -> Self { Self { held: Some(::std::rc::Rc::new(value)) } }
    /// The value, moved out where nothing else holds it.
    fn take(mut self) -> T where T: Clone { self.held.take().map_or_else(|| unreachable!("a nested value was taken twice"), ::std::rc::Rc::unwrap_or_clone) }
}
impl<T: 'static> Clone for SmeltNested<T> { fn clone(&self) -> Self { Self { held: self.held.clone() } } }
impl<T: 'static> ::std::ops::Deref for SmeltNested<T> { type Target = T; fn deref(&self) -> &T { self.held.as_deref().unwrap_or_else(|| unreachable!("a nested value was read after it was taken")) } }
impl<T: 'static> Drop for SmeltNested<T> {
    fn drop(&mut self) {
        let Some(held) = self.held.take() else { return };
        if ::std::rc::Rc::strong_count(&held) != 1 { return; }
        let is_inside = SMELT_NESTED_WAITING.with_borrow_mut(|(is_freeing, waiting)| {
            waiting.push(held);
            ::std::mem::replace(is_freeing, true)
        });
        if is_inside { return; }
        while let Some(next) = SMELT_NESTED_WAITING.with_borrow_mut(|(is_freeing, waiting)| { let next = waiting.pop(); *is_freeing = next.is_some(); next }) { drop(next); }
    }
}

// @smelt:item-end
