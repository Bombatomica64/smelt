//! The types that reach places of small programs.

use anyhow::{Context, Result, ensure};

/// The types that reach the annotation of `source` written as `annotated`, whose
/// type is what follows its last colon or arrow.
fn reaching(source: &str, annotated: &str) -> Result<Vec<String>> {
    let text = format!(
        "from collections.abc import Collection, Iterable, Iterator, Mapping, Sequence\nfrom dataclasses import dataclass, field, replace\nfrom typing import Protocol\n{source}"
    );
    let at = text
        .find(annotated)
        .with_context(|| format!("no {annotated} in the source"))?;
    let start = annotated
        .rfind([':', '>'])
        .map_or(0, |colon| colon.saturating_add(2));
    let offset = u32::try_from(at.saturating_add(start))?;
    Ok(crate::resolve_module_types(&text, "main")?
        .slot_types_at(offset)
        .to_vec())
}

/// An annotation as it is written, and what reaches it.
type Expected<'a> = (&'a str, &'a [&'a str]);

/// Checks what reaches several annotations of `source`.
fn check(source: &str, expected: &[Expected<'_>]) -> Result<()> {
    for (annotated, types) in expected {
        let found = reaching(source, annotated)?;
        ensure!(found == *types, "{annotated}: {found:?} for {types:?}");
    }
    Ok(())
}

#[test]
fn an_attribute_holds_what_its_parameter_is_given() -> Result<()> {
    let source = "class Holder:\n    def __init__(self, items: Iterable[int]) -> None:\n        self.items: Iterable[int] = items\n\nd = {1: 'a'}\nHolder([1])\nHolder(d.keys())\nHolder([2])\nHolder(items=(1, 2))\n";
    let types: &[&str] = &["list[int]", "dict_keys[int, str]", "tuple[int, ...]"];
    check(
        source,
        &[
            ("(self, items: Iterable[int]", types),
            ("self.items: Iterable[int]", types),
        ],
    )
}

#[test]
fn a_name_an_attribute_and_a_result_hold_what_they_are_given() -> Result<()> {
    check(
        "xs: Iterable[int] = [1]\nxs = {1}\n",
        &[("xs: Iterable[int]", &["list[int]", "set[int]"])],
    )?;
    check(
        "def pick(b: bool) -> Iterable[int]:\n    if b:\n        return (1,) if b else [1]\n    return range(3)\n",
        &[(
            "-> Iterable[int]",
            &["tuple[int, ...]", "list[int]", "range"],
        )],
    )?;
    check(
        "class A:\n    def __init__(self) -> None:\n        self.xs: Iterable[int] = [1]\n\na = A()\na.xs = {2}\n",
        &[("self.xs: Iterable[int]", &["list[int]", "set[int]"])],
    )?;
    // What one place gives another goes through a call, a name and an attribute.
    let chain = "def one() -> Iterable[int]:\n    return [1]\ndef two() -> Iterable[int]:\n    held = one()\n    return held\nclass A:\n    def __init__(self) -> None:\n        self.xs = two()\nlast: Iterable[int] = A().xs\n";
    check(
        chain,
        &[
            ("two() -> Iterable[int]", &["list[int]"]),
            ("last: Iterable[int]", &["list[int]"]),
        ],
    )
}

#[test]
fn an_override_is_the_place_of_what_it_overrides() -> Result<()> {
    let source = "class Base:\n    def items(self) -> Iterable[int]:\n        return [1]\n    def take(self, xs: Iterable[int]) -> int:\n        return sum(xs)\nclass Child(Base):\n    def items(self) -> Iterable[int]:\n        return {2}\n    def take(self, xs: Iterable[int]) -> int:\n        return max(xs)\nBase().take([1])\nChild().take((1, 2))\n";
    check(
        source,
        &[
            ("items(self) -> Iterable[int]", &["list[int]", "set[int]"]),
            ("xs: Iterable[int]", &["list[int]", "tuple[int, ...]"]),
        ],
    )?;
    // A class implements a protocol without naming it.
    let protocol = "class Source(Protocol):\n    def items(self) -> Iterable[int]: ...\nclass A:\n    def items(self) -> Iterable[int]:\n        return {2}\ndef use(s: Source) -> None: ...\nuse(A())\n";
    check(protocol, &[("items(self) -> Iterable[int]", &["set[int]"])])
}

#[test]
fn a_subclass_gives_the_parameter_of_its_base() -> Result<()> {
    let source = "class Base:\n    def __init__(self, xs: Iterable[int]) -> None:\n        self.xs = xs\nclass Child(Base):\n    def __init__(self, ys: Iterable[int]) -> None:\n        super().__init__(ys)\nBase([1])\nChild({2})\n";
    check(
        source,
        &[
            ("(self, xs: Iterable[int]", &["list[int]", "set[int]"]),
            ("ys: Iterable[int]", &["set[int]"]),
        ],
    )
}

#[test]
fn a_field_of_a_dataclass_is_given_by_its_construction() -> Result<()> {
    let source = "@dataclass\nclass P:\n    xs: Sequence[int]\n    ys: Sequence[int] = ()\nP([1])\nP((1,), ys=[2])\n";
    check(
        source,
        &[
            ("xs: Sequence[int]", &["list[int]", "tuple[int, ...]"]),
            ("ys: Sequence[int]", &["tuple[int, ...]", "list[int]"]),
        ],
    )?;
    check(
        &format!("{source}replace(P([1]), xs=range(3))\n"),
        &[("xs: Sequence[int]", &[])],
    )
}

#[test]
fn a_value_of_no_known_type_leaves_a_place_without_an_answer() -> Result<()> {
    let holder = "from typing import Any\nclass Holder:\n    def __init__(self, items: Iterable[int]) -> None:\n        self.items = items\nHolder([1])\n";
    for unknown in [
        "def f(x: Any) -> None:\n    Holder(x)\n",
        "held = list(map(Holder, [[1], [2]]))\n",
        "args = ({1},)\nHolder(*args)\n",
    ] {
        check(
            &format!("{holder}{unknown}"),
            &[("items: Iterable[int]", &[])],
        )
        .with_context(|| unknown.to_owned())?;
    }
    // A class that is asked about, or whose method is called, is not called.
    check(
        &format!("{holder}h: object = 1\nprint(isinstance(h, Holder))\n"),
        &[("items: Iterable[int]", &["list[int]"])],
    )
}

#[test]
fn places_that_give_each_other_have_one_answer() -> Result<()> {
    let source = "class A:\n    def __init__(self, xs: Iterable[int], n: int) -> None:\n        self.xs: Iterable[int] = xs\n        if n:\n            self.next = A(self.xs, n - 1)\nA({1}, 2)\n";
    check(
        source,
        &[
            ("(self, xs: Iterable[int]", &["set[int]"]),
            ("self.xs: Iterable[int]", &["set[int]"]),
        ],
    )?;
    // What it holds would be a type with itself in it.
    let holds_itself = "class A:\n    def __init__(self) -> None:\n        self.xs: Iterable[object] = [1]\n    def wrap(self) -> None:\n        self.xs = [self.xs]\n";
    check(holds_itself, &[("self.xs: Iterable[object]", &[])])?;
    let rows = "rows: list[Iterable[object]] = [[1]]\nrows.append(rows)\nrows.append({2})\n";
    check(rows, &[("Iterable[object]] = [", &[])])?;
    let deeper = "class A:\n    def __init__(self) -> None:\n        self.rows: list[Iterable[object]] = [[1]]\n    def wrap(self) -> None:\n        self.rows.append([self.rows])\n        self.rows = [self.rows, *self.rows]\n";
    check(deeper, &[("Iterable[object]] = [", &[])])
}

#[test]
fn the_other_types_of_an_annotation_keep_their_values() -> Result<()> {
    check(
        "xs: Iterable[int] | None = None\nxs = [1]\n",
        &[("xs: Iterable[int]", &["list[int]"])],
    )?;
    check(
        "xs: str | Iterable[str] = 'a'\nxs = ['b']\n",
        &[("Iterable[str] =", &["list[str]"])],
    )
}

#[test]
fn a_container_without_items_is_one_of_the_place() -> Result<()> {
    check(
        "def pick(given: dict[str, int] | None) -> Mapping[str, int]:\n    return given or {}\n",
        &[("-> Mapping[str, int]", &["dict[str, int]"])],
    )?;
    check(
        "xs: Collection[str] = []\nxs = set()\nxs = ()\n",
        &[(
            "xs: Collection[str]",
            &["list[str]", "set[str]", "tuple[str, ...]"],
        )],
    )
}

#[test]
fn a_set_operator_gives_the_class_of_its_first_operand() -> Result<()> {
    let source = "from collections.abc import Set\ndef both(b: bool) -> Set[int]:\n    return frozenset({1}) if b else {2}\nmore: Set[int] = both(True) | {3}\nd = {1: 2}\nkeys: Set[int] = d.keys()\nkept: Set[int] = frozenset({1}) - both(True)\ndef shown() -> Set[int]:\n    return d.keys()\njoined: Set[int] = shown() | {3}\n";
    check(
        source,
        &[
            ("more: Set[int]", &["frozenset[int]", "set[int]"]),
            ("keys: Set[int]", &["dict_keys[int, int]"]),
            ("kept: Set[int]", &["frozenset[int]"]),
            ("joined: Set[int]", &["dict_keys[int, int]", "set[int]"]),
        ],
    )
}

#[test]
fn what_a_test_excludes_does_not_reach_a_place() -> Result<()> {
    check(
        "def rows(kind: str) -> Sequence[str]:\n    match kind:\n        case 'a':\n            return ['b']\n        case _:\n            return kind\n",
        &[("-> Sequence[str]", &["list[str]", "str"])],
    )
}

#[test]
fn items_of_a_type_parameter_are_those_of_the_reader() -> Result<()> {
    let source = "class Bag[T]:\n    def __init__(self, items: Collection[T]) -> None:\n        self.items = items\nBag([1])\nBag({'a'})\nheld: Collection[int] = Bag([1]).items\n";
    check(
        source,
        &[
            ("items: Collection[T]", &["list[T]", "set[T]"]),
            ("held: Collection[int]", &["list[int]", "set[int]"]),
        ],
    )
}

#[test]
fn the_items_of_a_container_are_a_place() -> Result<()> {
    let source = "class Index:\n    def __init__(self) -> None:\n        self.groups: dict[str, Iterable[int]] = {}\n    def put(self, name: str, items: Iterable[int]) -> None:\n        self.groups[name] = items\nindex = Index()\nevery: list[Iterable[int]] = list(index.groups.values())\nindex.put('a', {1})\nindex.groups.setdefault('b', [2])\nheld = index.groups\nheld.update({'c': (3,)})\nfor name, one in index.groups.items():\n    kept: Iterable[int] = one\n";
    let types: &[&str] = &["set[int]", "list[int]", "tuple[int, ...]"];
    check(
        source,
        &[
            ("Iterable[int]] = {}", types),
            ("Iterable[int]] = list(", types),
            ("kept: Iterable[int]", types),
        ],
    )?;
    let default =
        "rows: dict[str, Iterable[int]] = {'a': [1]}\none: Iterable[int] = rows.get('a', (2,))\n";
    let either: &[&str] = &["list[int]", "tuple[int, ...]"];
    check(default, &[("one: Iterable[int]", either)])?;
    // Who has the list can put a value in it.
    let shared = "class A:\n    def __init__(self, rows: list[Iterable[int]]) -> None:\n        self.rows = rows\nrows: list[Iterable[int]] = [[1]]\na = A(rows)\na.rows.append({2})\n";
    let both: &[&str] = &["list[int]", "set[int]"];
    check(
        shared,
        &[("Iterable[int]] = [", both), ("Iterable[int]])", both)],
    )?;
    check(
        "from typing import Any\ndef f(x: Any) -> None:\n    rows: list[Iterable[int]] = [[1]]\n    rows.append(x)\n",
        &[("Iterable[int]] = [", &[])],
    )
}

#[test]
fn a_generator_gives_its_result() -> Result<()> {
    check(
        "def numbers(b: bool) -> Iterable[int]:\n    if b:\n        yield 1\nxs: Iterable[int] = numbers(True)\nns = [1]\nxs = (n for n in ns)\n",
        &[("xs: Iterable[int]", &["Iterator[int]"])],
    )
}

/// An argument by name is an entry of the dictionary, as is each of a `**` mapping.
#[test]
fn a_dictionary_is_given_what_it_is_passed_by_name() -> Result<()> {
    let both: &[&str] = &["list[int]", "set[int]"];
    let made = "rows: dict[str, Iterable[int]] = dict(a=[1])\nrows['b'] = {2}\n";
    check(made, &[("Iterable[int]]", both)])?;
    let updated = "rows: dict[str, Iterable[int]] = {'a': [1]}\nrows.update(b={2})\n";
    check(updated, &[("Iterable[int]]", both)])?;
    let filled = "from collections import defaultdict\nrows: defaultdict[str, Iterable[int]] = defaultdict(list, a={2})\n";
    check(filled, &[("Iterable[int]]", both)])?;
    let spread = "more = {'a': {2}}\nrows: dict[str, Iterable[int]] = dict([('c', [1])], **more)\n";
    check(spread, &[("Iterable[int]]", &["set[int]", "list[int]"])])
}

/// `rows[0:1] = given` puts the items of `given` in the list, and not `given`.
#[test]
fn a_slice_is_given_items() -> Result<()> {
    let source = "from collections import deque\nfrom collections.abc import MutableSequence\nother: list[Sequence[int]] = [[1]]\nrows: MutableSequence[int] = [1]\nrows[0:1] = deque([2])\n";
    check(source, &[("rows: MutableSequence[int]", &["list[int]"])])?;
    let items = "rows: list[Sequence[int]] = [[1]]\nrows[0:1] = [(2, 3)]\n";
    check(
        items,
        &[("Sequence[int]]", &["list[int]", "tuple[int, ...]"])],
    )
}

/// Each of `a, b = one, other` is given the part beside it; of a value that is
/// not written out, nothing is known.
#[test]
fn unpacked_places_are_given_the_parts_beside_them() -> Result<()> {
    let head = "class Node:\n    def __init__(self, kids: Iterable[int]) -> None:\n        self.kids: Iterable[int] = kids\na = Node([1])\nb = Node({2})\n";
    let both: &[&str] = &["list[int]", "set[int]"];
    let slot = "Iterable[int] = kids";
    check(
        &format!("{head}a.kids, b.kids = b.kids, a.kids\n"),
        &[(slot, both)],
    )?;
    let stored = "rows: dict[str, Iterable[int]] = {'a': [1]}\nn, rows['b'] = 3, {2}\n";
    check(stored, &[("Iterable[int]]", both)])?;
    let read = "def two() -> tuple[set[int], int]:\n    return {2}, 3\nrows: dict[str, Iterable[int]] = {'a': [1]}\nrows['b'], n = two()\n";
    check(read, &[("Iterable[int]]", &[])])
}
