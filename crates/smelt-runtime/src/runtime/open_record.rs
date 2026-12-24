// Conversions of erased objects to typed records that are still running.
//
// An erased object may contain itself (`a.next = a`), so converting its fields
// may meet the object again. Each object has one typed record per record type
// for the length of a conversion: a visit that finds the object open answers
// the record that conversion will finish, and the cycle closes there as it
// does in JavaScript.
//
// The generated code runs the steps in this order
// (`crate::reference_origin` in the code generator):
//
//     open -> convert the fields -> take `lent` and fill it -> close
//
// * No cell and no table is borrowed while a field is converted, so a getter
//   may convert, throw or catch in between.
// * A visit that nothing meets again allocates nothing here: the record to
//   lend is made on demand.
// * A finished record may hold one that is still open. It becomes the object's
//   own record (`smelt_adopt`) only once every record lent out is finished; a
//   conversion that throws takes the ones it finished along with it.

// @smelt:item SmeltOpenRecord when open_records
/// What the running conversions have open, oldest first.
#[derive(Default)]
struct SmeltOpenRecords {
    entries: Vec<SmeltOpenEntry>,
    //~ The position of each entry by its object and record type.
    positions: SmeltFieldMap<(usize, ::std::any::TypeId), usize>,
    //~ How many entries are lent out and not finished.
    unfinished: usize,
}

/// One erased object under conversion to one record type.
struct SmeltOpenEntry {
    key: (usize, ::std::any::TypeId),
    //~ The record other visits of the object answer, once one asked for it.
    record: Option<Box<dyn ::std::any::Any>>,
    finished: bool,
    //~ Makes the finished record the object's own.
    adopt: Option<Box<dyn FnOnce()>>,
}

impl SmeltOpenRecords {
    //~ Take out every entry from `start` on.
    fn take_from(&mut self, start: usize) -> Vec<SmeltOpenEntry> {
        let taken = self.entries.split_off(start.min(self.entries.len()));
        for entry in &taken {
            self.positions.remove(&entry.key);
            if entry.record.is_some() && !entry.finished { self.unfinished -= 1; }
        }
        taken
    }
}

thread_local! { static SMELT_OPEN_RECORDS: ::std::cell::RefCell<SmeltOpenRecords> = ::std::cell::RefCell::default(); }

/// The conversion of one erased object to a record of type `T`, from before its
/// first field is read. Dropping it unfinished forgets the record.
struct SmeltOpenRecord<T: 'static> {
    object: usize,
    position: usize,
    //~ Gives a record the object's identity, where it is to adopt the object.
    identify: Option<fn(&T, usize)>,
    closed: bool,
}

#[allow(dead_code)]
impl<T: Clone + Default + 'static> SmeltOpenRecord<T> {
    //~ Open the conversion of the object `object`, or answer the record it is
    //~ already being converted to.
    fn open(object: usize, identify: Option<fn(&T, usize)>) -> Result<Self, T> {
        let key = (object, ::std::any::TypeId::of::<T>());
        let met = SMELT_OPEN_RECORDS.with(|open| {
            let open = &mut *open.borrow_mut();
            let position = open.entries.len();
            match open.positions.entry(key) {
                ::std::collections::hash_map::Entry::Occupied(found) => Ok(*found.get()),
                ::std::collections::hash_map::Entry::Vacant(free) => {
                    free.insert(position);
                    open.entries.push(SmeltOpenEntry { key, record: None, finished: false, adopt: None });
                    Err(position)
                }
            }
        });
        match met {
            Err(position) => Ok(Self { object, position, identify, closed: false }),
            Ok(position) => Err(Self::lend(object, position, identify)),
        }
    }
    //~ The record of the entry at `position`, made empty when nobody asked before.
    fn lend(object: usize, position: usize, identify: Option<fn(&T, usize)>) -> T {
        if let Some(record) = Self::held(position) { return record; }
        let record = T::default();
        if let Some(identify) = identify { identify(&record, object); }
        SMELT_OPEN_RECORDS.with(|open| {
            let open = &mut *open.borrow_mut();
            if let Some(entry) = open.entries.get_mut(position) {
                entry.record = Some(Box::new(record.clone()));
                open.unfinished += 1;
            }
        });
        record
    }
    fn held(position: usize) -> Option<T> {
        SMELT_OPEN_RECORDS.with(|open| open.borrow().entries.get(position).and_then(|entry| entry.record.as_ref()).and_then(|record| record.downcast_ref::<T>()).cloned())
    }
    //~ The empty record another visit was answered, which this one has to fill.
    fn lent(&self) -> Option<T> { Self::held(self.position) }
    //~ End the conversion with its finished `record`.
    fn close(self, record: &T) { self.finish(record, None::<(&(), fn(&(), &T))>); }
    //~ End the conversion with its finished `record`, which `adopt` makes the
    //~ record of the object behind `source`.
    fn close_adopting<S: Clone + 'static>(self, record: &T, source: &S, adopt: fn(&S, &T)) { self.finish(record, Some((source, adopt))); }
    fn finish<S: Clone + 'static>(mut self, record: &T, adopting: Option<(&S, fn(&S, &T))>) {
        self.closed = true;
        let settled = SMELT_OPEN_RECORDS.with(|open| {
            let open = &mut *open.borrow_mut();
            let entry = open.entries.get_mut(self.position)?;
            entry.finished = true;
            if entry.record.is_some() { open.unfinished -= 1; }
            (open.unfinished == 0).then(|| open.take_from(self.position))
        });
        let Some(settled) = settled else {
            //~ It may hold a record that is still open: wait for that one.
            if let Some(identify) = self.identify { identify(record, self.object); }
            let adopt = adopting.map(|(source, adopt)| {
                let (source, record) = (source.clone(), record.clone());
                Box::new(move || adopt(&source, &record)) as Box<dyn FnOnce()>
            });
            let record: Box<dyn ::std::any::Any> = Box::new(record.clone());
            SMELT_OPEN_RECORDS.with(|open| {
                if let Some(entry) = open.borrow_mut().entries.get_mut(self.position) { entry.record = Some(record); entry.adopt = adopt; }
            });
            return;
        };
        for adopt in settled.into_iter().filter_map(|entry| entry.adopt) { adopt(); }
        if let Some((source, adopt)) = adopting { adopt(source, record); }
    }
}

impl<T: 'static> Drop for SmeltOpenRecord<T> {
    fn drop(&mut self) {
        if self.closed { return; }
        //~ Dropped outside the borrow: a record's own drop may run code.
        let forgotten = SMELT_OPEN_RECORDS.with(|open| open.borrow_mut().take_from(self.position));
        drop(forgotten);
    }
}

/// Give the record `lent` the contents of `cell`, the cell of the same record
/// built field by field.
#[allow(dead_code)]
fn smelt_fill_lent_cell<I: 'static>(lent: ::std::rc::Rc<dyn ::std::any::Any>, cell: &::std::cell::RefCell<I>) {
    if let Ok(lent) = lent.downcast::<::std::cell::RefCell<I>>() { lent.swap(cell); }
}

// @smelt:if js_string
/// The properties `members` of a function, as the record they are converted
/// from, under the function's own identity.
#[allow(dead_code)]
fn smelt_function_as_members(function: &SmeltUnknown, members: impl IntoIterator<Item = (JsString, SmeltUnknown)>) -> SmeltRecord<JsString, SmeltUnknown> {
    let id = if let SmeltUnknown::Function(function) = function { /*@if function_identity*/smelt_function_identity_of(/*@end*/::std::rc::Rc::as_ptr(function) as *const () as usize/*@if function_identity*/)/*@end*/ } else { smelt_next_object_id() };
    SmeltRecord::with_id_from_entries(id, members.into_iter().filter(|(_, value)| !matches!(value, SmeltUnknown::Undefined)))
}
// @smelt:end
// @smelt:item-end
