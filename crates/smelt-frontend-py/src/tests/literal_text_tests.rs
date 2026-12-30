//! What a declaration states about the texts of its value
//! ([`smelt_hir::literal_texts`]).

use super::*;

/// The unions `source` declares, in the order it does: the text of each declaration and
/// its texts, with the alias that names them. `async` stands for what calling an `async`
/// function gives.
fn stated(source: &str) -> Result<Vec<String>, String> {
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let mut found = Vec::new();
    for (span, texts) in &ctx.krate.literal_texts {
        let start = usize::try_from(span.start).map_err(|error| error.to_string())?;
        let end = usize::try_from(span.end).map_err(|error| error.to_string())?;
        let declares = source.get(start..end).ok_or("a span outside the module")?;
        let line = declares.lines().next().unwrap_or_default();
        let (of, union) = match (&texts.own, texts.inside.as_slice()) {
            (Some(own), []) => ("", own),
            (None, [(_, inside)]) => ("async ", inside.own.as_ref().ok_or("nothing inside")?),
            _ => return Err(format!("`{line}` states {texts:?}")),
        };
        let name = union.name.as_deref().unwrap_or_default();
        found.push((
            start,
            end,
            format!("{line} = {of}{name}({})", union.texts().join("|")),
        ));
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
            "async def b(one: Literal['x', None], two: Union[Literal['x'], Literal['y']]) -> Mode: = async Mode(fast|slow)",
            "one: Literal['x', None] = (x)",
            "two: Union[Literal['x'], Literal['y']] = (x|y)",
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
