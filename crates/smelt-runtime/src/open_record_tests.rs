// Conversions of erased objects that contain themselves.
//
// A test plays the generated code: it opens the object, converts what the
// object holds, fills the record that was lent meanwhile and closes.

use ::std::cell::{Cell, RefCell};
use ::std::rc::Rc;

/// A generated record that may hold itself: `interface Chain { id; next? }`.
#[derive(Clone, Default)]
struct Chain(Rc<RefCell<ChainInner>>);

#[derive(Default)]
struct ChainInner {
    id: u32,
    next: Option<Chain>,
}

thread_local! {
    /// The ids of the objects whose record was adopted, in order.
    static ADOPTED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// One erased object: its own number, and the object `next` names.
struct Erased {
    next: Option<usize>,
    /// Whether reading a required field throws after `next` is converted.
    broken: bool,
}

/// Convert the object `at` of `heap`, as the generated code does.
fn convert(heap: &[Erased], at: usize) -> Result<Chain, String> {
    let open = match SmeltOpenRecord::<Chain>::open(at, None) {
        Err(met) => return Ok(met),
        Ok(open) => open,
    };
    let next = heap[at].next.map(|next| convert(heap, next)).transpose()?;
    if heap[at].broken {
        return Err(format!("object {at} misses a field"));
    }
    let id = u32::try_from(at).map_err(|error| error.to_string())?;
    let cell = Rc::new(RefCell::new(ChainInner { id, next }));
    let built = if let Some(lent) = open.lent() {
        lent.0.swap(&cell);
        lent
    } else {
        Chain(cell)
    };
    open.close_adopting(&built, &at, |object, _| {
        ADOPTED.with(|adopted| adopted.borrow_mut().push(*object));
    });
    Ok(built)
}

/// The objects adopted since the last call, sorted.
fn adopted() -> Vec<usize> {
    let mut adopted = ADOPTED.with(RefCell::take);
    adopted.sort_unstable();
    adopted
}

/// How many conversions are open on this thread.
fn open_conversions() -> (usize, usize, usize) {
    SMELT_OPEN_RECORDS.with(|open| {
        let open = open.borrow();
        (open.entries.len(), open.positions.len(), open.unfinished)
    })
}

fn erased(next: Option<usize>) -> Erased {
    Erased {
        next,
        broken: false,
    }
}

fn next(chain: &Chain) -> Chain {
    chain.0.borrow().next.clone().expect("a next record")
}

#[test]
fn an_object_that_holds_itself_is_one_record() {
    let chain = convert(&[erased(Some(0))], 0).expect("a record");
    assert!(Rc::ptr_eq(&next(&chain).0, &chain.0));
    assert_eq!(adopted(), [0]);
    assert_eq!(open_conversions(), (0, 0, 0));
}

/// 0 -> 1 -> 2 -> 1: only the inner two are on the cycle.
#[test]
fn a_cycle_behind_an_object_closes_where_it_does_in_javascript() {
    let heap = [erased(Some(1)), erased(Some(2)), erased(Some(1))];
    let outer = convert(&heap, 0).expect("a record");
    let first = next(&outer);
    assert_eq!((outer.0.borrow().id, first.0.borrow().id), (0, 1));
    assert!(Rc::ptr_eq(&next(&next(&first)).0, &first.0));
    assert_eq!(adopted(), [0, 1, 2]);
    assert_eq!(open_conversions(), (0, 0, 0));
}

/// Object 1 is finished while 0, which it holds, is still open: were it the
/// object's own record already, the throw of 0 would leave it holding an empty
/// record for good.
#[test]
fn a_conversion_that_throws_leaves_no_record_adopted() {
    let mut heap = [erased(Some(1)), erased(Some(0))];
    heap[0].broken = true;
    assert!(convert(&heap, 0).is_err());
    assert_eq!(adopted(), [0_usize; 0]);
    assert_eq!(open_conversions(), (0, 0, 0));

    heap[0].broken = false;
    let chain = convert(&heap, 0).expect("a record");
    assert!(Rc::ptr_eq(&next(&next(&chain)).0, &chain.0));
    assert_eq!(adopted(), [0, 1]);
}

/// A field that throws and is caught (a getter's own `try`) takes only its own
/// conversions along.
#[test]
fn a_caught_throw_leaves_the_outer_conversion_open() {
    let mut heap = [erased(None), erased(Some(2)), erased(Some(1))];
    heap[1].broken = true;
    let outer = SmeltOpenRecord::<Chain>::open(0, None)
        .ok()
        .expect("nothing is open");
    assert!(convert(&heap, 1).is_err());
    assert_eq!(open_conversions(), (1, 1, 0));
    let met = SmeltOpenRecord::<Chain>::open(0, None).err();
    let lent = outer
        .lent()
        .expect("the record the second visit was answered");
    assert!(Rc::ptr_eq(&met.expect("an open record").0, &lent.0));
    outer.close(&lent);
    assert_eq!(open_conversions(), (0, 0, 0));
    assert_eq!(adopted(), [0_usize; 0]);
}

/// The same object read at two record types is two records.
#[test]
fn each_record_type_has_its_own_record() {
    #[derive(Clone, Default)]
    struct Other(Rc<Cell<u32>>);

    let chain = SmeltOpenRecord::<Chain>::open(7, None);
    let other = SmeltOpenRecord::<Other>::open(7, None);
    assert!(chain.is_ok() && other.is_ok());
    drop((other, chain));
    assert_eq!(open_conversions(), (0, 0, 0));
}

/// An object that nothing meets again makes no second record, and a finished
/// one is forgotten: the next conversion of the object starts anew.
#[test]
fn an_object_met_once_lends_nothing() {
    let heap = [erased(Some(1)), erased(None)];
    let first = convert(&heap, 0).expect("a record");
    let second = convert(&heap, 0).expect("a record");
    assert!(!Rc::ptr_eq(&first.0, &second.0));
    assert_eq!(adopted(), [0, 0, 1, 1]);
    assert_eq!(open_conversions(), (0, 0, 0));
}
