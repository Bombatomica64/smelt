//! Notes that say too little: [`Notes::of`] never gives them, so no program
//! shows that [`Decided::settles`] refuses them.

use super::super::region::Later;
use super::super::{Answer, Block, Body, Path, Step};
use super::{Decided, EXACT_FIELDS, Notes, Reach, Uses};

/// The name filled first, which owns its value.
const FIRST: usize = 0;
/// The name that the one site fills from it.
const SECOND: usize = 1;

/// A function that fills [`FIRST`], hands it to [`SECOND`] and then takes
/// `rest` in a second block, where `second_owns` says whether the site moves.
fn handed_on(rest: Vec<Step>, second_owns: bool) -> (Body, Answer) {
    let first = vec![
        Step::Fresh {
            place: 1,
            name: FIRST,
        },
        Step::Site {
            site: 0,
            to: SECOND,
            from: FIRST,
            path: Path::new(),
        },
    ];
    let body = Body {
        blocks: vec![
            Block {
                steps: first,
                next: vec![1],
            },
            Block {
                steps: rest,
                next: Vec::new(),
            },
        ],
    };
    let answer = Answer {
        owns: vec![vec![true, second_owns]],
        copies: vec![false],
    };
    (body, answer)
}

#[test]
fn a_reference_that_the_next_block_does_not_know_is_refused() {
    let refilled = Step::Fresh {
        place: 2,
        name: FIRST,
    };
    let (body, answer) = handed_on(vec![refilled, Step::Look(SECOND, Path::new())], false);
    let decided = Decided {
        answer: &answer,
        function: 0,
        exact: EXACT_FIELDS,
    };
    let mut notes = Notes::of(&body, decided, Uses::of(&body).starts);
    notes.reach = vec![Reach::new(); 2];
    assert!(!decided.settles(&body, &notes));
}

#[test]
fn a_reference_that_no_later_step_uses_may_be_left_out() {
    let refilled = Step::Fresh {
        place: 2,
        name: FIRST,
    };
    let (body, answer) = handed_on(vec![refilled, Step::Look(FIRST, Path::new())], false);
    let decided = Decided {
        answer: &answer,
        function: 0,
        exact: EXACT_FIELDS,
    };
    let notes = Notes::of(&body, decided, Uses::of(&body).starts);
    assert_eq!(notes.reach, vec![Reach::new(); 2]);
    assert!(decided.settles(&body, &notes));
}

#[test]
fn a_later_use_that_the_block_does_not_know_is_refused() {
    let (body, answer) = handed_on(vec![Step::Look(FIRST, Path::new())], true);
    let decided = Decided {
        answer: &answer,
        function: 0,
        exact: EXACT_FIELDS,
    };
    let mut notes = Notes::of(&body, decided, Uses::of(&body).starts);
    notes.live = vec![Later::default(); 2];
    assert!(!decided.settles(&body, &notes));
}
