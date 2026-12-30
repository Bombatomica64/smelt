//! `argparse`.
//!
//! `add_argument` and the calls that read a command line have rows of their own names, with
//! `__smelt_` before them: the frontend writes those calls in the place of the program's
//! (`command_line.rs`), with the functions that store the words in the typed options. In a
//! signature `Options` is the record of those.

use super::PyLibraryKind::{Constructor, Method};
use super::PyLibraryRow;

/// A function or method of `argparse`.
const fn row(name: &'static str, signature: &'static str, rust: &'static str) -> PyLibraryRow {
    PyLibraryRow::new(Method, name, signature, rust).keeps_functions()
}

/// The rows of `argparse`.
pub(super) const ROWS: &[PyLibraryRow] = &[
    PyLibraryRow::new(
        Constructor,
        "argparse.ArgumentParser",
        "(prog: str | None = None, usage: str | None = None, description: str | None = None, epilog: str | None = None, parents: list[ArgumentParser] = [], formatter_class: HelpFormat = 'HelpFormatter', *, add_help: bool = True, allow_abbrev: bool = True) -> ArgumentParser",
        "SmeltPyArgumentParser::create",
    ),
    row(
        "argparse.ArgumentParser.__smelt_argument__",
        "(self, flags: list[str], dest: str, takes: str, metavar: list[str] | None, choices: list[str] | None, help: str | None, hidden: bool, required: bool, kind: str, shown: list[str], store: Callable[[Options, list[str], str], None], unset: Callable[[Options], None]) -> None",
        "SmeltPyArgumentParser::argument",
    ),
    row(
        "argparse.ArgumentParser.__smelt_help__",
        "(self, flags: list[str], help: str | None) -> None",
        "SmeltPyArgumentParser::help_argument",
    ),
    row(
        "argparse.ArgumentParser.__smelt_version__",
        "(self, flags: list[str], help: str | None, version: str | None) -> None",
        "SmeltPyArgumentParser::version_argument",
    ),
    row(
        "argparse.ArgumentParser.__smelt_default__",
        "(self, dest: str, unset: Callable[[Options], None]) -> None",
        "SmeltPyArgumentParser::default_of",
    )
    .never_raises(),
    row(
        "argparse.ArgumentParser.__smelt_commands__",
        "(self, dest: str | None, required: bool, help: str | None, title: str | None, description: str | None, metavar: str | None, prog: str | None, store: Callable[[Options, list[str], str], None], unset: Callable[[Options], None]) -> _SubParsersAction",
        "SmeltPyArgumentParser::command_table",
    ),
    row(
        "argparse.ArgumentParser.__smelt_parse__",
        "(self, words: list[str] | None, options: Options) -> Options",
        "SmeltPyArgumentParser::parsed",
    ),
    row(
        "argparse.ArgumentParser.__smelt_parse_known__",
        "(self, words: list[str] | None, options: Options) -> tuple[Options, list[str]]",
        "SmeltPyArgumentParser::parsed_known",
    ),
    row(
        "argparse.ArgumentParser.__smelt_error__",
        "(self, message: str) -> BaseException",
        "SmeltPyArgumentParser::error_exit",
    )
    .never_raises(),
    row(
        "argparse.ArgumentParser.__smelt_exit__",
        "(self, status: int = 0, message: str | None = None) -> BaseException",
        "SmeltPyArgumentParser::status_exit",
    )
    .never_raises(),
    row(
        "argparse.ArgumentParser.add_argument_group",
        "(self, title: str | None = None, description: str | None = None) -> ArgumentParser",
        "SmeltPyArgumentParser::argument_group",
    )
    .never_raises(),
    row(
        "argparse.ArgumentParser.add_mutually_exclusive_group",
        "(self, *, required: bool = False) -> ArgumentParser",
        "SmeltPyArgumentParser::exclusive_group",
    )
    .never_raises(),
    row(
        "argparse.ArgumentParser.print_help",
        "(self) -> None",
        "SmeltPyArgumentParser::print_help",
    ),
    row(
        "argparse.ArgumentParser.print_usage",
        "(self) -> None",
        "SmeltPyArgumentParser::print_usage",
    )
    .never_raises(),
    row(
        "argparse.ArgumentParser.format_help",
        "(self) -> str",
        "SmeltPyArgumentParser::help",
    ),
    row(
        "argparse.ArgumentParser.format_usage",
        "(self) -> str",
        "SmeltPyArgumentParser::usage",
    )
    .never_raises(),
    row(
        "argparse._SubParsersAction.add_parser",
        "(self, name: str, *, help: str | None = None, aliases: list[str] = [], prog: str | None = None, usage: str | None = None, description: str | None = None, epilog: str | None = None, parents: list[ArgumentParser] = [], formatter_class: HelpFormat = 'HelpFormatter', add_help: bool = True, allow_abbrev: bool = True) -> ArgumentParser",
        "SmeltPyCommands::add_parser",
    ),
];
