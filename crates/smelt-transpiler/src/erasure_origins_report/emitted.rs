//! What the emitted Rust says, read from its text alone.
//!
//! The erased uses come from the plan: MIR types and the decisions made about
//! them. This reads the program Smelt writes from that plan without asking the
//! plan anything, so an emitter that spells another type than the one planned
//! shows as a difference. It also finds the conversions Smelt writes into
//! functions of their own, which no source line stands for: each is given the
//! operation that made it, read from its signature.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use smelt_codegen_rust::{
    PRELUDE_END_MARKER, PYTHON_VALUE_TYPE, PlannedSignature, RECORD_ADAPTER_HELPER_PREFIX,
    RECORD_CONVERSION_HELPER_PREFIX, RECORD_VIEW_HELPER_PREFIX, VALUE_ERASURE_HELPER_PREFIX,
};

/// The words an erased value is spelled with.
const ERASED: [&str; 3] = ["SmeltUnknown", "SmeltErasedFunction", PYTHON_VALUE_TYPE];

/// What a conversion does with the static type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Operation {
    /// It gives an erased value a type with no erased part.
    Restores,
    /// It erases a typed value.
    Erases,
    /// It goes from one type to another, both or neither with an erased part.
    Adapts,
}

/// One conversion Smelt wrote a function for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Helper {
    /// Its name.
    pub(super) name: String,
    /// What makes Smelt write one.
    pub(super) made_for: String,
    /// What it does.
    pub(super) operation: Operation,
    /// The type it takes.
    pub(super) source: String,
    /// The type it gives.
    pub(super) target: String,
    /// Whether an erased part is inside a larger type on either side.
    pub(super) nested: bool,
    /// The calls of it in the emitted program.
    pub(super) calls: usize,
    /// The emitted functions calling it.
    pub(super) used_in: BTreeSet<String>,
}

/// A function whose emitted signature is not the planned one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Difference {
    /// What the plan says.
    pub(super) planned: PlannedSignature,
    /// The erased parameters and result emitted under that name, per function.
    pub(super) emitted: Vec<(usize, bool)>,
}

/// What the emitted program of one input says.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Emitted {
    /// Words naming the erased value outside the runtime.
    pub(super) words: usize,
    /// Functions whose emitted signature is erased where the plan says.
    pub(super) agree: usize,
    /// Planned functions not emitted as a function of their name.
    pub(super) absent: usize,
    /// Those that differ.
    pub(super) differ: Vec<Difference>,
    /// The conversions.
    pub(super) helpers: Vec<Helper>,
}

/// One function of the emitted text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Function<'text> {
    /// Its name.
    name: &'text str,
    /// Its generic parameters with their bounds.
    generics: &'text str,
    /// Its parameters without a receiver, as written.
    parameters: Vec<&'text str>,
    /// Its result type; empty for none.
    result: &'text str,
    /// The text from its body to the next function.
    body: &'text str,
}

impl Emitted {
    /// Read `source`, and compare its functions with `planned`.
    pub(super) fn of(source: &str, planned: &[PlannedSignature]) -> Self {
        let program = source
            .split_once(PRELUDE_END_MARKER)
            .map_or(source, |(_, program)| program);
        let functions = functions(program);
        let mut by_name = BTreeMap::<&str, Vec<(usize, bool)>>::new();
        for function in &functions {
            by_name
                .entry(function.name)
                .or_default()
                .push(function.erased());
        }
        let mut read = Self {
            words: words(program).filter(|word| ERASED.contains(word)).count(),
            helpers: helpers(&functions),
            ..Self::default()
        };
        for signature in planned {
            match by_name.get(signature.name.as_str()) {
                None => read.absent = read.absent.saturating_add(1),
                Some(found) if found.contains(&(signature.parameters, signature.result)) => {
                    read.agree = read.agree.saturating_add(1);
                }
                Some(found) => read.differ.push(Difference {
                    planned: signature.clone(),
                    emitted: found.clone(),
                }),
            }
        }
        read
    }
}

impl Function<'_> {
    /// How many parameters are erased, and whether the result is.
    fn erased(&self) -> (usize, bool) {
        let parameters = self
            .parameters
            .iter()
            .filter(|parameter| {
                spells_erased(parameter)
                    || words(parameter)
                        .any(|word| bound_of(self.generics, word).is_some_and(spells_erased))
            })
            .count();
        (parameters, spells_erased(returned(self.result)))
    }
}

/// The value a function of the result type `result` gives when it does not
/// throw: what is thrown is not a result the source declares.
fn returned(result: &str) -> &str {
    let Some(inner) = result
        .strip_prefix("Result<")
        .and_then(|rest| rest.strip_suffix('>'))
    else {
        return result;
    };
    split_arguments(inner).first().copied().unwrap_or(result)
}

/// The conversions among `functions`, with their calls.
fn helpers(functions: &[Function<'_>]) -> Vec<Helper> {
    let mut found: BTreeMap<&str, Helper> = functions
        .iter()
        .filter_map(|function| Some((function.name, helper(function)?)))
        .collect();
    for function in functions {
        for word in words(function.body) {
            if let Some(called) = found.get_mut(word) {
                called.calls = called.calls.saturating_add(1);
                called.used_in.insert(function.name.to_owned());
            }
        }
    }
    found.into_values().collect()
}

/// `function` as a conversion; `None` when it is not one.
fn helper(function: &Function<'_>) -> Option<Helper> {
    let made_for = [
        (
            RECORD_CONVERSION_HELPER_PREFIX,
            "an erased value read as a class or a callable",
        ),
        (
            RECORD_ADAPTER_HELPER_PREFIX,
            "a record handed to a place of another record type",
        ),
        (
            RECORD_VIEW_HELPER_PREFIX,
            "a record seen at other type arguments",
        ),
        (
            VALUE_ERASURE_HELPER_PREFIX,
            "a typed value handed to an erased place",
        ),
    ]
    .into_iter()
    .find(|(prefix, _)| function.name.starts_with(prefix))?
    .1;
    let (_, source) = function.parameters.first()?.split_once(": ")?;
    let target = function.result;
    let operation = match (spells_erased(source), spells_erased(target)) {
        (true, false) => Operation::Restores,
        (false, true) => Operation::Erases,
        (true, true) | (false, false) => Operation::Adapts,
    };
    let nested = [source, target]
        .into_iter()
        .any(|spelled| spells_erased(spelled) && !ERASED.contains(&spelled));
    Some(Helper {
        name: function.name.to_owned(),
        made_for: made_for.to_owned(),
        operation,
        source: source.to_owned(),
        target: target.to_owned(),
        nested,
        calls: 0,
        used_in: BTreeSet::new(),
    })
}

/// Whether `text` names the erased value.
fn spells_erased(text: &str) -> bool {
    words(text).any(|word| ERASED.contains(&word))
}

/// The identifiers of `text`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !(letter.is_alphanumeric() || letter == '_'))
        .filter(|word| !word.is_empty())
}

/// The bound of the generic parameter `name` in `generics`.
fn bound_of<'text>(generics: &'text str, name: &str) -> Option<&'text str> {
    split_arguments(generics).into_iter().find_map(|parameter| {
        let (declared, bound) = parameter.split_once(':')?;
        (declared.trim() == name).then_some(bound)
    })
}

/// The functions of `text`, in order. One is a line starting with `fn` after
/// its visibility and qualifiers, as `rustfmt` and Smelt both write it.
fn functions(text: &str) -> Vec<Function<'_>> {
    let mut starts = Vec::new();
    let mut offset = 0_usize;
    for line in text.split_inclusive('\n') {
        if let Some(at) = name_offset(line) {
            starts.push(offset.saturating_add(at));
        }
        offset = offset.saturating_add(line.len());
    }
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    starts
        .iter()
        .zip(ends)
        .filter_map(|(start, end)| function(text.get(*start..end)?))
        .collect()
}

/// Where the name of the function `line` declares starts.
fn name_offset(line: &str) -> Option<usize> {
    let mut rest = line.trim_start();
    while let Some(after) = ["pub(crate) ", "pub ", "const ", "async "]
        .iter()
        .find_map(|word| rest.strip_prefix(word))
    {
        rest = after;
    }
    let named = rest.strip_prefix("fn ")?;
    Some(line.len().saturating_sub(named.len()))
}

/// The function whose text starts at its name.
fn function(text: &str) -> Option<Function<'_>> {
    let name_end = text.find(['<', '('])?;
    let (name, after_name) = text.split_at_checked(name_end)?;
    let (generics, after_generics) = if after_name.starts_with('<') {
        enclosed(after_name)?
    } else {
        ("", after_name)
    };
    let (parameters, after_parameters) = enclosed(after_generics)?;
    let body_start = after_parameters
        .find(" {")
        .or_else(|| after_parameters.find(';'))?;
    let (signature_end, body) = after_parameters.split_at_checked(body_start)?;
    let result = signature_end
        .trim()
        .strip_prefix("->")
        .map_or("", |spelled| {
            spelled.split(" where ").next().unwrap_or(spelled)
        })
        .trim();
    Some(Function {
        name,
        generics,
        parameters: split_arguments(parameters)
            .into_iter()
            .filter(|parameter| !is_receiver(parameter))
            .collect(),
        result,
        body,
    })
}

/// Whether `parameter` is the receiver of a method.
fn is_receiver(parameter: &str) -> bool {
    let name = parameter.split(':').next().unwrap_or(parameter);
    matches!(name.trim_start_matches(['&', ' ']), "self" | "mut self")
}

/// What the bracket `text` starts with encloses, and the text after it.
fn enclosed(text: &str) -> Option<(&str, &str)> {
    let end = depths(text).find_map(|(at, _, depth)| (depth == 0).then_some(at))?;
    Some((text.get(1..end)?, text.get(end.saturating_add(1)..)?))
}

/// The parts of `text` between the commas outside every bracket.
fn split_arguments(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0_usize;
    for (at, letter, depth) in depths(text) {
        if letter == ',' && depth == 0 {
            parts.extend(text.get(from..at));
            from = at.saturating_add(1);
        }
    }
    parts.extend(text.get(from..));
    parts.retain(|part| !part.trim().is_empty());
    parts.into_iter().map(str::trim).collect()
}

/// Each letter of `text` with its place and the brackets open after it. The
/// arrow of a function type closes nothing.
fn depths(text: &str) -> impl Iterator<Item = (usize, char, usize)> {
    let mut depth = 0_usize;
    let mut before = ' ';
    text.char_indices().map(move |(at, letter)| {
        match letter {
            '<' | '(' | '[' | '{' => depth = depth.saturating_add(1),
            '>' if before == '-' => {}
            '>' | ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        before = letter;
        (at, letter, depth)
    })
}

#[cfg(test)]
mod tests;
