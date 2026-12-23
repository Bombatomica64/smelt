// The steps of a loop over a Python `dict` or `set` that raise when the loop
// changed its size.

// @smelt:item smelt_py_next_position when py_walk
/// Where a loop over a `dict` or `set` goes next: `next`, unless the collection
/// changed size since the loop began.
//~ `CPython`'s rule, checked at every step: a `len` other than the `size` at the
//~ start raises. When the size is the same but entries were replaced, a dict's
//~ loop reaches the new ones, and raises if it finds one more than there were at
//~ the start (`seen`). A set's order is by hash in `CPython`, so what its loop
//~ sees then is not defined: this one stops after as many members as there were.
#[allow(dead_code)]
fn smelt_py_next_position(set: bool, next: usize, end: usize, len: usize, size: usize, seen: usize) -> Result<usize, Box<dyn ::std::error::Error>> {
    let message = if len != size {
        if set { "Set changed size during iteration" } else { "dictionary changed size during iteration" }
    } else if next < end && seen >= size {
        if set { return Ok(end); }
        "dictionary keys changed during iteration"
    } else {
        return Ok(next);
    };
    Err(SmeltPyException::new(&["RuntimeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message.to_owned())]).into_error())
}

// @smelt:item-end
// @smelt:item smelt_py_collection_iterator when py_walk & iterator_result
/// An iterator over a `dict` or `set` that holds `size` entries now.
//~ `probe` answers the first position at or after another, the end and the
//~ length; `at` reads the entry at a position.
#[allow(dead_code)]
fn smelt_py_collection_iterator<Y: 'static>(set: bool, size: usize, probe: impl Fn(usize) -> (usize, usize, usize) + 'static, at: impl Fn(usize) -> Option<Y> + 'static) -> SmeltGenerator<Y, (), ()> {
    let (mut from, mut seen) = (0_usize, 0_usize);
    SmeltGenerator::new(move |_command| {
        let (next, end, len) = probe(from);
        let position = smelt_py_next_position(set, next, end, len, size, seen)?;
        Ok(at(position).map_or(SmeltGeneratorResult::Complete(()), |value| { from = position.saturating_add(1); seen = seen.saturating_add(1); SmeltGeneratorResult::Yielded(value) }))
    })
}

// @smelt:item-end
