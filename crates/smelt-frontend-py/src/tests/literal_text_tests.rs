//! What a declaration states about the texts of its value
//! ([`smelt_hir::literal_texts`]).

use smelt_hir::literal_texts::LiteralTextNote;

use super::*;

/// The unions `source` declares, in the order it does: the text of each declaration and
/// what it states.
fn stated(source: &str) -> Result<Vec<String>, String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let mut found = Vec::new();
    for LiteralTextNote { span, texts, .. } in &ctx.krate.literal_texts {
        let start = usize::try_from(span.start).map_err(|error| error.to_string())?;
        let end = usize::try_from(span.end).map_err(|error| error.to_string())?;
        let declares = source.get(start..end).ok_or("a span outside the module")?;
        let line = declares.lines().next().unwrap_or_default();
        found.push((start, end, format!("{line} = {texts}")));
    }
    found.sort();
    Ok(found.into_iter().map(|(_, _, spelled)| spelled).collect())
}

/// Asserts what `source` states.
fn check(source: &str, expected: &[&str]) -> TestResult {
    let found = stated(source)?;
    if found == expected {
        Ok(())
    } else {
        Err(format!("stated {found:#?}, not {expected:#?}"))
    }
}

#[test]
fn an_annotation_states_the_texts_it_lists() -> TestResult {
    check(
        py!("from typing import Final, Literal, Optional, Union
Mode = Literal['slow', 'fast']
Wider = Mode | Literal['off']
def a(mode: Mode, wider: 'Wider') -> Optional[Mode]:
    return mode
async def b(one: Literal['x', None], two: Union[Literal['x'], Literal['y']]) -> Mode:
    return 'fast'
def c(text: str, mixed: Literal['x', 1], either: Mode | int, listed: list[Mode]) -> None:
    held: Final[Mode] = 'fast'
"),
        &[
            "def a(mode: Mode, wider: 'Wider') -> Optional[Mode]: = Mode(fast|slow)",
            "mode: Mode = Mode(fast|slow)",
            "wider: 'Wider' = Wider(fast|off|slow)",
            "async def b(one: Literal['x', None], two: Union[Literal['x'], Literal['y']]) -> Mode: = 0: Mode(fast|slow)",
            "one: Literal['x', None] = (x)",
            "two: Union[Literal['x'], Literal['y']] = (x|y)",
            "listed: list[Mode] = 0: Mode(fast|slow)",
            "held = Mode(fast|slow)",
            "held: Final[Mode] = 'fast' = Mode(fast|slow)",
        ],
    )
}

#[test]
fn an_attribute_is_declared_as_the_parameter_stored_in_it() -> TestResult {
    check(
        py!("from typing import Literal
Mode = Literal['slow', 'fast']
class Car:
    def __init__(self, mode: Mode, name: str) -> None:
        self.mode = mode
        self.name = name
        self.state = 'idle'
"),
        &[
            "mode: Mode = Mode(fast|slow)",
            "self.mode = Mode(fast|slow)",
        ],
    )
}

#[test]
fn a_union_in_another_type_is_stated_by_its_position() -> TestResult {
    check(
        py!("from typing import Annotated, Callable, Literal, Protocol
Mode = Literal['slow', 'fast']
Modes = list[Mode]
def a(all: Modes, by: 'dict[Mode, Modes]', many: tuple[Mode, ...], some: frozenset[Mode]) -> None:
    pass
def b(next: Callable[[int, Mode], Mode], held: Annotated[Modes | None, 'x']) -> None:
    pass
class Shop(Protocol):
    mode: Mode
    def pick(self, name: str, mode: Mode) -> Mode: ...
"),
        &[
            "all: Modes = 0: Mode(fast|slow)",
            "by: 'dict[Mode, Modes]' = 0: Mode(fast|slow), 1: 0: Mode(fast|slow)",
            "many: tuple[Mode, ...] = 0: Mode(fast|slow)",
            "some: frozenset[Mode] = 0: 0: Mode(fast|slow)",
            "next: Callable[[int, Mode], Mode] = 1: Mode(fast|slow), 2: Mode(fast|slow)",
            "held: Annotated[Modes | None, 'x'] = 0: Mode(fast|slow)",
            "mode = Mode(fast|slow)",
            "mode: Mode = Mode(fast|slow)",
            "def pick(self, name: str, mode: Mode) -> Mode: ... = 1: Mode(fast|slow), 2: Mode(fast|slow)",
        ],
    )
}
