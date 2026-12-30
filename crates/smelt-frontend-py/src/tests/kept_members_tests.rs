//! Which annotations keep the object put in their slot.

use std::collections::BTreeSet;

use crate::kept_members::KeptMembers;

/// The text of each annotation or name of `source` that keeps more than it says, with
/// its line and the classes it keeps.
fn kept(source: &str) -> Vec<(usize, String, Vec<String>)> {
    let members = KeptMembers::read([("main.py", source)], &BTreeSet::new());
    let mut found = Vec::new();
    for (range, classes) in members.of_module("main.py") {
        let start = usize::from(range.start());
        let line = source[..=start].lines().count();
        found.push((
            line,
            source[start..usize::from(range.end())].to_owned(),
            classes.to_vec(),
        ));
    }
    found.sort();
    found
}

const COLOR: &str = "class Color(StrEnum):\n    RED = \"red\"\n";

#[test]
fn a_variable_between_an_argument_and_an_answer_keeps_the_member() {
    let source = format!(
        "{COLOR}def last(values: list[str]) -> str:\n    found = \"\"\n    for value in values:\n        found = value\n    return found\nprint(repr(last([\"a\", Color.RED])))\n"
    );
    let color = || vec!["Color".to_owned()];
    // The items of `values`, then the answer.
    assert_eq!(
        kept(&source),
        [
            (3, "str".to_owned(), color()),
            (3, "str".to_owned(), color()),
            (4, "found".to_owned(), color()),
            (5, "value".to_owned(), color()),
            (6, "found".to_owned(), color()),
        ]
    );
}

/// The spelled places of [`kept`], each with its classes.
fn kept_places(source: &str) -> Vec<(usize, String)> {
    let found = kept(source).into_iter();
    found
        .map(|(line, _, classes)| (line, classes.join("|")))
        .collect()
}

#[test]
fn a_slot_that_nothing_asks_about_keeps_the_text() {
    let source = format!(
        "{COLOR}def doubled(value: str) -> str:\n    return value * 2\ndoubled(Color.RED)\n"
    );
    assert_eq!(kept_places(&source), []);
}

#[test]
fn a_slot_that_no_member_reaches_keeps_the_text() {
    let source = format!(
        "{COLOR}def told(value: str) -> bool:\n    return isinstance(value, Color)\ntold(\"a\")\n"
    );
    assert_eq!(kept_places(&source), []);
}

#[test]
fn a_float_that_is_asked_for_an_int_keeps_it() {
    let source =
        "def told(value: float) -> bool:\n    return isinstance(value, int)\ntold(1)\ntold(1.5)\n";
    assert_eq!(kept_places(source), [(1, "int".to_owned())]);
}

#[test]
fn a_field_a_dataclass_takes_by_its_place_keeps_the_member() {
    let source = format!(
        "{COLOR}class Base:\n    color: str\nclass Job(Base):\n    count: int\njob = Job(Color.RED, 2)\nisinstance(job.color, Color)\nisinstance(job.count, Color)\n"
    );
    assert_eq!(kept_places(&source), [(4, "Color".to_owned())]);
}

#[test]
fn a_function_called_through_a_field_keeps_the_member() {
    let source = format!(
        "{COLOR}def kind(value: str) -> bool:\n    return isinstance(value, Color)\nclass Rule:\n    check: Callable[[str], bool]\nrule = Rule(kind)\nrule.check(Color.RED)\n"
    );
    // So does the type of the field, which says what it is called with.
    let color = || "Color".to_owned();
    assert_eq!(kept_places(&source), [(3, color()), (6, color())]);
}

#[test]
fn items_given_by_a_star_keep_the_member() {
    let source = format!(
        "{COLOR}def kind(value: str) -> bool:\n    return isinstance(value, Color)\nkind(*[Color.RED])\n"
    );
    assert_eq!(kept_places(&source), [(3, "Color".to_owned())]);
}

#[test]
fn nested_classes_of_one_name_are_told_apart() {
    let source = "class Machine:\n    class State(StrEnum):\n        IDLE = \"idle\"\nclass Lamp:\n    class State(StrEnum):\n        ON = \"on\"\ndef told(value: str) -> bool:\n    return isinstance(value, Lamp.State)\ntold(Machine.State.IDLE)\ntold(Lamp.State.ON)\n";
    assert_eq!(kept_places(source), [(7, "Lamp.State".to_owned())]);
}

#[test]
fn a_name_imported_as_another_is_the_one_it_stands_for() {
    let levels =
        format!("{COLOR}def told(value: str) -> bool:\n    return isinstance(value, Color)\n");
    let main = "from levels import Color as Paint, told as say\nsay(Paint.RED)\n";
    let members = KeptMembers::read(
        [("levels.py", levels.as_str()), ("main.py", main)],
        &BTreeSet::new(),
    );
    let kept = members.of_module("levels.py").map(|(_, classes)| classes);
    assert_eq!(kept.collect::<Vec<_>>(), [["Color".to_owned()]]);
}

#[test]
fn an_item_two_containers_deep_keeps_the_member() {
    let source = format!(
        "{COLOR}held = {{}}\nheld[\"k\"] = [Color.RED]\nfirst = held[\"k\"]\nfor each in first:\n    print(repr(each))\n"
    );
    let names: Vec<_> = kept(&source).into_iter().map(|(_, name, _)| name).collect();
    // `held` is where it is made, and where an item is put in it.
    assert_eq!(names, ["held", "held", "first", "each"]);
}

#[test]
fn a_plain_text_is_no_container_of_what_is_printed_beside_it() {
    let source = format!(
        "{COLOR}def put(name: str) -> None:\n    label = name\n    print([label])\nput(Color.RED)\ndef other(name: str) -> None:\n    for letter in name:\n        print(letter)\nother(\"a\")\n"
    );
    assert_eq!(
        kept_places(&source),
        [(3, "Color".to_owned()), (4, "Color".to_owned())]
    );
}
