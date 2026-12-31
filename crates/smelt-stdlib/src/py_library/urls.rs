//! Python URL parsing and form decoding.
use super::PyLibraryKind::{Function, Method, Property};
use super::PyLibraryRow;

/// A component or derived value of the parsed URL.
const fn field(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Property, name, signature, rust)
        .only_answers()
        .never_raises()
}

/// Text URLs and query strings.
pub(super) const ROWS: &[PyLibraryRow] = &[
    PyLibraryRow::new(
        Function,
        "urllib.parse.urlparse",
        "(url: str, scheme: str = '', allow_fragments: bool = True) -> ParseResult",
        "SmeltPyParseResult::parse",
    ).only_answers(),
    field(
        "urllib.parse.ParseResult.scheme",
        "(self) -> str",
        "SmeltPyParseResult::scheme",
    ),
    field(
        "urllib.parse.ParseResult.netloc",
        "(self) -> str",
        "SmeltPyParseResult::netloc",
    ),
    field(
        "urllib.parse.ParseResult.hostname",
        "(self) -> str | None",
        "SmeltPyParseResult::hostname",
    ),
    field(
        "urllib.parse.ParseResult.path",
        "(self) -> str",
        "SmeltPyParseResult::path",
    ),
    field(
        "urllib.parse.ParseResult.params",
        "(self) -> str",
        "SmeltPyParseResult::params",
    ),
    field(
        "urllib.parse.ParseResult.query",
        "(self) -> str",
        "SmeltPyParseResult::query",
    ),
    field(
        "urllib.parse.ParseResult.fragment",
        "(self) -> str",
        "SmeltPyParseResult::fragment",
    ),
    PyLibraryRow::new(
        Method,
        "urllib.parse.ParseResult.geturl",
        "(self) -> str",
        "SmeltPyParseResult::geturl",
    ).only_answers().never_raises(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.parse_qsl",
        "(qs: str, keep_blank_values: bool = False, strict_parsing: bool = False, *, separator: str = '&') -> list[tuple[str, str]]",
        "SmeltPyParseResult::pairs",
    ).only_answers(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.parse_qs",
        "(qs: str, keep_blank_values: bool = False, strict_parsing: bool = False, *, separator: str = '&') -> dict[str, list[str]]",
        "SmeltPyParseResult::groups",
    ).only_answers(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.urlencode",
        "(query: list[tuple[str, str]], doseq: bool = False, safe: str = '') -> str",
        "SmeltPyParseResult::encode_pairs",
    ).only_answers().never_raises(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.urlencode",
        "(query: dict[str, str], doseq: bool = False, safe: str = '') -> str",
        "SmeltPyParseResult::encode_map",
    ).only_answers().never_raises(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.quote",
        "(string: str, safe: str = '/') -> str",
        "SmeltPyParseResult::quote",
    ).only_answers().never_raises(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.quote_plus",
        "(string: str, safe: str = '') -> str",
        "SmeltPyParseResult::quote_plus",
    ).only_answers().never_raises(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.unquote",
        "(string: str) -> str",
        "SmeltPyParseResult::unquote",
    ).only_answers().never_raises(),
    PyLibraryRow::new(
        Function,
        "urllib.parse.unquote_plus",
        "(string: str) -> str",
        "SmeltPyParseResult::unquote_plus",
    ).only_answers().never_raises(),
];
