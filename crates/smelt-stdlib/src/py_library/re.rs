//! `re`: patterns, matches and the functions over them.

use super::PyLibraryKind::{Function, Method, Property};
use super::PyLibraryRow;

/// A function whose answer is all it does. Compiling a pattern can raise, and
/// so can asking for a group.
const fn row(
    kind: super::PyLibraryKind,
    name: &'static str,
    signature: &'static str,
    rust: &'static str,
) -> PyLibraryRow {
    PyLibraryRow::new(kind, name, signature, rust).only_answers()
}

/// The same, of a function that cannot fail.
const fn tells(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    row(Property, name, signature, rust).never_raises()
}

/// A function that runs one of the program's for each match.
const fn replaces(
    kind: super::PyLibraryKind,
    name: &'static str,
    signature: &'static str,
    rust: &'static str,
) -> PyLibraryRow {
    PyLibraryRow::new(kind, name, signature, rust)
}

/// The functions of `re` and the methods of `re.Pattern` and `re.Match`.
pub(super) const ROWS: &[PyLibraryRow] = &[
    row(
        Function,
        "re.compile",
        "(pattern: str, flags: int = 0) -> Pattern",
        "SmeltPyPattern::compile",
    ),
    row(
        Function,
        "re.compile",
        "(pattern: Pattern, flags: int = 0) -> Pattern",
        "SmeltPyPattern::recompile",
    ),
    row(
        Function,
        "re.search",
        "(pattern: CompiledPattern, string: str, flags: PatternFlags = 0) -> Match | None",
        "SmeltPyPattern::search",
    ),
    row(
        Function,
        "re.match",
        "(pattern: CompiledPattern, string: str, flags: PatternFlags = 0) -> Match | None",
        "SmeltPyPattern::match_start",
    ),
    row(
        Function,
        "re.fullmatch",
        "(pattern: CompiledPattern, string: str, flags: PatternFlags = 0) -> Match | None",
        "SmeltPyPattern::full_match",
    ),
    row(
        Function,
        "re.finditer",
        "(pattern: CompiledPattern, string: str, flags: PatternFlags = 0) -> Iterator[Match]",
        "SmeltPyPattern::find_iter",
    )
    .never_raises(),
    row(
        Function,
        "re.findall",
        "(pattern: CompiledPattern, string: str, flags: PatternFlags = 0) -> list[GroupTexts]",
        "SmeltPyPattern::find_all",
    ),
    row(
        Function,
        "re.split",
        "(pattern: TakenGroupsPattern, string: str, maxsplit: int = 0, flags: PatternFlags = 0) -> list[str]",
        "SmeltPyPattern::split_plain",
    ),
    row(
        Function,
        "re.split",
        "(pattern: CompiledPattern, string: str, maxsplit: int = 0, flags: PatternFlags = 0) -> list[object]",
        "SmeltPyPattern::split_held",
    ),
    row(
        Function,
        "re.sub",
        "(pattern: CompiledPattern, repl: str, string: str, count: int = 0, flags: PatternFlags = 0) -> str",
        "SmeltPyPattern::sub",
    ),
    replaces(
        Function,
        "re.sub",
        "(pattern: CompiledPattern, repl: Callable[[Match], str], string: str, count: int = 0, flags: PatternFlags = 0) -> str",
        "SmeltPyPattern::sub_with",
    ),
    row(
        Function,
        "re.subn",
        "(pattern: CompiledPattern, repl: str, string: str, count: int = 0, flags: PatternFlags = 0) -> tuple[str, int]",
        "SmeltPyPattern::subn",
    ),
    replaces(
        Function,
        "re.subn",
        "(pattern: CompiledPattern, repl: Callable[[Match], str], string: str, count: int = 0, flags: PatternFlags = 0) -> tuple[str, int]",
        "SmeltPyPattern::subn_with",
    ),
    row(
        Function,
        "re.escape",
        "(pattern: str) -> str",
        "smelt_py_re_escape",
    )
    .never_raises(),
    row(
        Method,
        "re.Pattern.search",
        "(self, string: str) -> Match | None",
        "SmeltPyPattern::search",
    ),
    row(
        Method,
        "re.Pattern.search",
        "(self, string: str, pos: int = 0, endpos: int = 9223372036854775807) -> Match | None",
        "SmeltPyPattern::search_in",
    ),
    row(
        Method,
        "re.Pattern.match",
        "(self, string: str) -> Match | None",
        "SmeltPyPattern::match_start",
    ),
    row(
        Method,
        "re.Pattern.match",
        "(self, string: str, pos: int = 0, endpos: int = 9223372036854775807) -> Match | None",
        "SmeltPyPattern::match_start_in",
    ),
    row(
        Method,
        "re.Pattern.fullmatch",
        "(self, string: str) -> Match | None",
        "SmeltPyPattern::full_match",
    ),
    row(
        Method,
        "re.Pattern.fullmatch",
        "(self, string: str, pos: int = 0, endpos: int = 9223372036854775807) -> Match | None",
        "SmeltPyPattern::full_match_in",
    ),
    row(
        Method,
        "re.Pattern.finditer",
        "(self, string: str) -> Iterator[Match]",
        "SmeltPyPattern::find_iter",
    )
    .never_raises(),
    row(
        Method,
        "re.Pattern.finditer",
        "(self, string: str, pos: int = 0, endpos: int = 9223372036854775807) -> Iterator[Match]",
        "SmeltPyPattern::find_iter_in",
    )
    .never_raises(),
    row(
        Method,
        "re.Pattern.findall",
        "(self, string: str) -> list[GroupTexts]",
        "SmeltPyPattern::find_all",
    ),
    row(
        Method,
        "re.Pattern.findall",
        "(self, string: str, pos: int = 0, endpos: int = 9223372036854775807) -> list[GroupTexts]",
        "SmeltPyPattern::find_all_in",
    ),
    row(
        Method,
        "re.Pattern.split",
        "(self: TakenGroups, string: str, maxsplit: int = 0) -> list[str]",
        "SmeltPyPattern::split_plain",
    ),
    row(
        Method,
        "re.Pattern.split",
        "(self, string: str, maxsplit: int = 0) -> list[object]",
        "SmeltPyPattern::split_held",
    ),
    row(
        Method,
        "re.Pattern.sub",
        "(self, repl: str, string: str, count: int = 0) -> str",
        "SmeltPyPattern::sub",
    ),
    replaces(
        Method,
        "re.Pattern.sub",
        "(self, repl: Callable[[Match], str], string: str, count: int = 0) -> str",
        "SmeltPyPattern::sub_with",
    ),
    row(
        Method,
        "re.Pattern.subn",
        "(self, repl: str, string: str, count: int = 0) -> tuple[str, int]",
        "SmeltPyPattern::subn",
    ),
    replaces(
        Method,
        "re.Pattern.subn",
        "(self, repl: Callable[[Match], str], string: str, count: int = 0) -> tuple[str, int]",
        "SmeltPyPattern::subn_with",
    ),
    tells(
        "re.Pattern.pattern",
        "(self) -> str",
        "SmeltPyPattern::source",
    ),
    tells("re.Pattern.flags", "(self) -> int", "SmeltPyPattern::flags"),
    tells(
        "re.Pattern.groups",
        "(self) -> int",
        "SmeltPyPattern::group_count",
    ),
    tells(
        "re.Pattern.groupindex",
        "(self) -> dict[str, int]",
        "SmeltPyPattern::group_index",
    ),
    row(
        Method,
        "re.Match.group",
        "(self, group: WholeMatch = 0, /) -> str",
        "SmeltPyMatch::whole",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.group",
        "(self, group: TakenNumber, /) -> str",
        "SmeltPyMatch::taken",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.group",
        "(self, group: TakenName, /) -> str",
        "SmeltPyMatch::taken_called",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.group",
        "(self, group: int, /) -> object",
        "SmeltPyMatch::group",
    ),
    row(
        Method,
        "re.Match.group",
        "(self, group: str, /) -> object",
        "SmeltPyMatch::group_called",
    ),
    row(
        Method,
        "re.Match.group",
        "(self, *groups: int) -> tuple[object, ...]",
        "SmeltPyMatch::groups_at",
    ),
    row(
        Method,
        "re.Match.group",
        "(self, *groups: str) -> tuple[object, ...]",
        "SmeltPyMatch::groups_called",
    ),
    row(
        Method,
        "re.Match.__getitem__",
        "(self, key: WholeMatch, /) -> str",
        "SmeltPyMatch::whole",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.__getitem__",
        "(self, key: TakenNumber, /) -> str",
        "SmeltPyMatch::taken",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.__getitem__",
        "(self, key: TakenName, /) -> str",
        "SmeltPyMatch::taken_called",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.__getitem__",
        "(self, key: int, /) -> object",
        "SmeltPyMatch::group",
    ),
    row(
        Method,
        "re.Match.__getitem__",
        "(self, key: str, /) -> object",
        "SmeltPyMatch::group_called",
    ),
    row(
        Method,
        "re.Match.groups",
        "(self, default: str) -> tuple[str, ...]",
        "SmeltPyMatch::groups_or",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.groups",
        "(self: TakenGroups, default: None = None) -> tuple[str, ...]",
        "SmeltPyMatch::taken_groups",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.groups",
        "(self, default: None = None) -> tuple[object, ...]",
        "SmeltPyMatch::groups",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.groupdict",
        "(self, default: str) -> dict[str, str]",
        "SmeltPyMatch::group_dict_or",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.groupdict",
        "(self: TakenGroups, default: None = None) -> dict[str, str]",
        "SmeltPyMatch::taken_group_dict",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.groupdict",
        "(self, default: None = None) -> dict[str, object]",
        "SmeltPyMatch::group_dict",
    )
    .never_raises(),
    row(
        Method,
        "re.Match.start",
        "(self, group: int = 0, /) -> int",
        "SmeltPyMatch::start",
    ),
    row(
        Method,
        "re.Match.start",
        "(self, group: str, /) -> int",
        "SmeltPyMatch::start_called",
    ),
    row(
        Method,
        "re.Match.end",
        "(self, group: int = 0, /) -> int",
        "SmeltPyMatch::end",
    ),
    row(
        Method,
        "re.Match.end",
        "(self, group: str, /) -> int",
        "SmeltPyMatch::end_called",
    ),
    row(
        Method,
        "re.Match.span",
        "(self, group: int = 0, /) -> tuple[int, int]",
        "SmeltPyMatch::span",
    ),
    row(
        Method,
        "re.Match.span",
        "(self, group: str, /) -> tuple[int, int]",
        "SmeltPyMatch::span_called",
    ),
    row(
        Method,
        "re.Match.expand",
        "(self, template: str) -> str",
        "SmeltPyMatch::expand",
    ),
    tells("re.Match.pos", "(self) -> int", "SmeltPyMatch::pos"),
    tells("re.Match.endpos", "(self) -> int", "SmeltPyMatch::endpos"),
    tells(
        "re.Match.lastindex",
        "(self) -> int | None",
        "SmeltPyMatch::last_index",
    ),
    tells(
        "re.Match.lastgroup",
        "(self) -> str | None",
        "SmeltPyMatch::last_name",
    ),
    tells("re.Match.string", "(self) -> str", "SmeltPyMatch::string"),
    tells("re.Match.re", "(self) -> Pattern", "SmeltPyMatch::pattern"),
];
