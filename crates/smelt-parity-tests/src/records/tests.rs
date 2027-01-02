//! What the records of a few tests say of an edit, and what is left of them after it.

use super::*;

/// Three functions, and tests that: ran `one`; contain `one` and ran `two`; were not
/// built; ran nothing. The first is named like the line above it.
const RECORDS: &str = "#functions\t|Held|one\t||two\tShown|Held|three\n\
                       functions_ran\ta1\t3\t1\tmain Held\n\
                       holds\tb1\t7\t2\tmain\n\
                       unbuilt\tc1\n\
                       none\td1\t\t\tmain\n";

/// The function `name` of `Held`.
fn held(name: &str) -> BTreeSet<Function> {
    BTreeSet::from([Function {
        of_trait: None,
        of_type: Some("Held".to_owned()),
        name: name.to_owned(),
    }])
}

/// The tests an edit concerns.
fn concerned(reach: &Reach) -> Vec<&'static str> {
    tests(RECORDS, reach).concerned.into_iter().collect()
}

/// An edit of the body of `one`.
fn body() -> Reach {
    Reach {
        ran: held("one"),
        ..Reach::default()
    }
}

#[test]
fn a_body_concerns_who_ran_it_and_a_signature_who_contains_it() {
    assert_eq!(concerned(&body()), ["functions_ran"]);
    let signature = Reach {
        linked: held("one"),
        ..Reach::default()
    };
    assert_eq!(concerned(&signature), ["functions_ran", "holds"]);
}

#[test]
fn a_program_that_differs_in_each_run_may_run_all_it_contains() {
    let varying = |name: &str| {
        let of = Function::parse(name).into_iter().collect();
        concerned(&Reach {
            varying: of,
            ..body()
        })
    };
    assert_eq!(varying("||two"), ["functions_ran", "holds"]);
    assert_eq!(varying("Shown|Held|three"), ["functions_ran"]);
}

#[test]
fn a_word_of_the_programs_own_code_concerns_it() {
    let named = Reach {
        named: BTreeSet::from(["Held".to_owned()]),
        ..Reach::default()
    };
    assert_eq!(concerned(&named), ["functions_ran"]);
}

#[test]
fn a_test_with_a_program_nobody_built_is_not_known() {
    let known = tests(RECORDS, &Reach::default()).known;
    assert_eq!(known, BTreeSet::from(["holds", "none", "functions_ran"]));
}

#[test]
fn a_functions_smallest_holder_is_named() {
    let names = ["|Held|one", "Shown|Held|three", "||four"];
    let functions = names.into_iter().filter_map(Function::parse).collect();
    let found = holders(RECORDS, &functions);
    let held: Vec<(String, &str)> = found
        .iter()
        .map(|(one, test)| (one.to_string(), *test))
        .collect();
    let expected = [
        ("|Held|one", "functions_ran"),
        ("Shown|Held|three", "holds"),
    ];
    assert_eq!(held, expected.map(|(one, test)| (one.to_owned(), test)));
}

#[test]
fn renewed_records_are_those_the_edit_left_and_those_of_the_run() {
    let run = "#functions\t|Held|one\nfunctions_ran\ta2\t1\t1\tmain\nholds\tb9\n";
    let after = renewed(
        RECORDS,
        run,
        &BTreeSet::from(["functions_ran", "none"]),
        &BTreeSet::from(["functions_ran", "none"]),
        &body(),
    );
    let known = tests(&after, &Reach::default()).known;
    // The program of `holds` has another text now, and nobody ran it.
    assert_eq!(known, BTreeSet::from(["none", "functions_ran"]));
    assert_eq!(
        tests(&after, &body()).concerned,
        BTreeSet::from(["functions_ran"])
    );
}

#[test]
fn a_test_the_edit_concerns_and_that_did_not_run_again_has_no_record() {
    let after = renewed(RECORDS, "", &BTreeSet::new(), &BTreeSet::new(), &body());
    let known = tests(&after, &Reach::default()).known;
    assert_eq!(known, BTreeSet::from(["holds", "none"]));
}

#[test]
fn a_test_that_failed_has_no_record() {
    let run = "#functions\t|Held|one\nholds\tb2\t1\t1\tmain\n";
    // `holds` left a program and failed; `none` failed before it built one.
    let asked = BTreeSet::from(["holds", "none"]);
    let after = renewed(RECORDS, run, &asked, &BTreeSet::new(), &Reach::default());
    let known = tests(&after, &Reach::default()).known;
    assert_eq!(known, BTreeSet::from(["functions_ran"]));
}

#[test]
fn what_a_run_left_out_is_not_known_after_the_next_edit_either() {
    let run = "#functions\t|Held|one\nfunctions_ran\ta1\t1\t1\tmain\n";
    let first = Reach {
        linked: held("one"),
        ..Reach::default()
    };
    // It concerns `functions_ran` and `holds`, and the time was over after one of them.
    let ran = BTreeSet::from(["functions_ran"]);
    let after = renewed(RECORDS, run, &ran, &ran, &first);
    for next in [Reach::default(), body()] {
        assert!(!tests(&after, &next).known.contains("holds"));
    }
    assert_eq!(tests(&after, &body()).concerned, ran);
    // Nor does a record come back with a run that left it out again.
    let none = BTreeSet::new();
    let again = renewed(&after, "", &none, &none, &Reach::default());
    assert_eq!(again, after);
}
