//! TypeScript 7 type facts for Smelt, resolved by the tsrs checker.
//!
//! # Why this crate exists
//!
//! Smelt's TypeScript frontend parses with oxc. Reconstructing types from
//! annotations alone degrades whatever it cannot evaluate (a conditional type
//! whose arms differ, a mapped type, an inferred call-site instantiation) to
//! `Type::Unknown`. TypeScript already computes all of those facts.
//!
//! tsrs (`oxc-project/tsrs`) is a function-by-function Rust port of the
//! TypeScript 7 checker (pinned to TypeScript 7.1.0-beta, matching all of
//! upstream's error and `.types` conformance baselines). This crate embeds it
//! as a library, the way `smelt-py-types` embeds `ty` for Python, and exposes
//! what it resolves as plain owned data:
//!
//! - [`TsTypeFacts::type_at`]: the checker's type for the node at an exact
//!   oxc span (expressions, identifiers, declaration names), with narrowing,
//!   contextual typing and generic inference already applied;
//! - [`TsTypeFacts::diagnostics`]: the program's TypeScript diagnostics, so
//!   the frontend can enforce "valid TypeScript" in-process instead of
//!   shelling out to `tsc`.
//!
//! # Batch model
//!
//! tsrs types are arena handles bound to the checker thread, and checking
//! recurses deeply (tsrs's CLI runs the checker on a 512 MiB stack). [`analyze`]
//! therefore builds the program, checks it, walks every file and converts all
//! types on one dedicated thread, then returns the owned [`TsTypeFacts`]. A
//! batch compiler asks for every expression's type anyway, so the eager walk
//! costs no more than lazy queries would.

mod contradicted_types;
mod convert;
mod diagnostics;
mod layered_fs;
mod missing_members;
mod module_edges;
mod node_types;
mod project;
mod prototype_owners;
mod shared_tuples;
mod unchecked_unions;
mod unchecked_values;
mod undefined_members;
mod void_results;
mod walk;

use std::collections::{HashMap, HashSet};
use std::fmt;

pub use module_edges::ModuleEdge;
pub use project::{
    CheckProgram, SourceInput, custom_conditions, declares_module, decorator_declarations,
    is_library_file,
};
pub use smelt_ts_model::{
    Absences, BuiltInSignatures, FileTypes, ParameterAbsences, SpanKey, TsDiagnostic,
    TsDiagnosticCategory, TsType, TsTypeFacts, TsTypeId, TsTypeKind, TsTypeTable, model,
};
use smelt_ts_model::{FileInstantiations, FileKeys, PrototypeOwners, TupleRead};

use crate::contradicted_types::Unkept;
use crate::convert::Converter;
use crate::missing_members::{Member, MissingMembers};
use crate::prototype_owners::{PrototypeNames, collect_owners, collect_signatures};
use crate::shared_tuples::SharedTuples;
use crate::unchecked_unions::UncheckedUnions;
use crate::unchecked_values::UncheckedValues;
use crate::undefined_members::UndefinedMembers;

/// Stack size of the checker thread; matches the tsrs command line.
const CHECKER_STACK_BYTES: usize = 512 << 20;

/// Failure to produce type facts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TsTypesError {
    /// The generated `tsconfig.json` was rejected.
    Config(String),
    /// An input file is missing from the built program.
    MissingFile(String),
    /// The checker thread could not start or panicked.
    Checker(String),
}

impl fmt::Display for TsTypesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(message) => {
                write!(formatter, "tsrs rejected the generated tsconfig: {message}")
            }
            Self::MissingFile(path) => {
                write!(formatter, "tsrs program has no source file `{path}`")
            }
            Self::Checker(message) => write!(formatter, "tsrs checker failed: {message}"),
        }
    }
}

impl std::error::Error for TsTypesError {}

/// What the checker made of a program ([`analyze_published`]).
#[derive(Debug)]
#[expect(clippy::exhaustive_enums, reason = "whoever asks handles both answers")]
pub enum Analysis {
    /// Its facts.
    Facts(Box<TsTypeFacts>),
    /// The types its packages declare and do not keep. Nothing else was asked: without
    /// them it is another program.
    Contradicted(Vec<UntypedPlace>),
}

/// A place in a source where the type `any` belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct UntypedPlace {
    /// The source, as [`SourceInput::path`] names it.
    pub path: String,
    /// Where the type starts that is written there.
    pub start: u32,
    /// Where it ends: at its start when there is none.
    pub end: u32,
}

impl UntypedPlace {
    /// Where it is in the text of its source.
    #[must_use]
    pub fn range(&self) -> std::ops::Range<usize> {
        let offset = |at: u32| usize::try_from(at).unwrap_or(usize::MAX);
        offset(self.start)..offset(self.end)
    }
}

/// Whether an analysis records the checker's spelling of every type
/// ([`TsType::display`]).
///
/// `typeToString` prints a type in full before truncating it, so spelling every
/// interned type costs time proportional to each type's size; on type-level
/// libraries whose instantiations nest deeply it dominates the whole analysis.
/// Lowering reads only a type's structure, so it omits them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Spellings {
    /// Record `typeToString` for every type (reports, tests, hovers).
    Recorded,
    /// Leave every [`TsType::display`] `None`.
    Omitted,
}

/// Type-checks `inputs` as one TypeScript program and collects its type
/// facts, spelling every type ([`Spellings::Recorded`]).
///
/// # Errors
///
/// Returns [`TsTypesError`] when the program cannot be configured, an input
/// is missing from the program, or the checker thread fails.
pub fn analyze(inputs: Vec<SourceInput>) -> Result<TsTypeFacts, TsTypesError> {
    analyze_with(inputs, Spellings::Recorded)
}

/// [`analyze`], choosing whether types carry their checker spelling.
///
/// The structure of every fact ([`TsType::kind`], [`TsType::alias`]) is the
/// same either way; only [`TsType::display`] differs.
///
/// # Errors
///
/// As [`analyze`].
pub fn analyze_with(
    inputs: Vec<SourceInput>,
    spellings: Spellings,
) -> Result<TsTypeFacts, TsTypesError> {
    analyze_program(CheckProgram::of_sources(inputs), spellings)
}

/// [`analyze_with`] over a whole [`CheckProgram`]: its declarations are in
/// the program and its imports resolve through its `module_edges`;
/// facts are collected for its sources only.
///
/// # Errors
///
/// As [`analyze`].
pub fn analyze_program(
    program: CheckProgram,
    spellings: Spellings,
) -> Result<TsTypeFacts, TsTypesError> {
    on_checker_thread(move || {
        let built = project::build_program(&program)?;
        collect_facts(&program.sources, built, spellings)
    })
}

/// [`analyze_program`] of one with code of packages ([`SourceInput::published`]), unless
/// that code contradicts a type it declares.
///
/// # Errors
///
/// As [`analyze`].
pub fn analyze_published(
    program: CheckProgram,
    spellings: Spellings,
) -> Result<Analysis, TsTypesError> {
    on_checker_thread(move || {
        let built = project::build_program(&program)?;
        let unkept = unkept_types(&program.sources, built)?;
        if unkept.contradicted.is_empty() {
            let unproved = (unkept.unproved.into_iter())
                .map(|place| (place.path, (place.start, place.end)))
                .collect();
            let facts = collect_facts(&program.sources, built, spellings)?;
            return Ok(Analysis::Facts(Box::new(
                facts.with_unproved_results(unproved),
            )));
        }
        Ok(Analysis::Contradicted(unkept.contradicted))
    })
}

/// What `ask` answers on a thread with the stack the checker needs.
fn on_checker_thread<A: Send + 'static>(
    ask: impl FnOnce() -> Result<A, TsTypesError> + Send + 'static,
) -> Result<A, TsTypesError> {
    std::thread::Builder::new()
        .name("smelt-tsrs".to_owned())
        .stack_size(CHECKER_STACK_BYTES)
        .spawn(ask)
        .map_err(|error| TsTypesError::Checker(error.to_string()))?
        .join()
        .map_err(|panic| TsTypesError::Checker(panic_message(panic.as_ref())))?
}

/// The parameters of `inputs` that an unchecked absent value reaches, by input
/// path and start, with the absent values it may be. Every converted union such a
/// value reaches elsewhere gets an arm for it.
fn unchecked_parameters(
    converter: &mut Converter<'_>,
    program: &tsrs_compiler::Program,
    inputs: &[SourceInput],
) -> Result<ParameterAbsences, TsTypesError> {
    let mut paths = HashMap::new();
    let mut files = Vec::new();
    let mut unchecked = UncheckedValues::default();
    for input in inputs {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or_else(|| TsTypesError::MissingFile(program_path.clone()))?;
        unchecked.collect(converter, file);
        files.push(file);
        paths.insert(program_path, input.path.as_str());
    }
    let mut unions = UncheckedUnions::default();
    for file in files {
        unions.collect(converter, file, unchecked.arguments());
    }
    let reached = unchecked.reached();
    converter.add_absences(&unions.reached(&unchecked.reached_by_name()));
    Ok(reached
        .into_iter()
        .filter_map(|((file, start), absences)| {
            Some((((*paths.get(&file)?).to_owned(), start), absences))
        })
        .collect())
}

/// Whether `inputs` read what a call of a `() => void` answers.
fn reads_void_results(
    converter: &mut Converter<'_>,
    program: &tsrs_compiler::Program,
    inputs: &[SourceInput],
) -> Result<bool, TsTypesError> {
    let own_files = inputs.iter().map(SourceInput::program_path).collect();
    for input in inputs {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or(TsTypesError::MissingFile(program_path))?;
        if void_results::reads_void_results(converter, file, &own_files) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The members of `inputs` a value can lack although its type requires them, by
/// input path and where the member's name starts.
fn missing_members(
    converter: &mut Converter<'_>,
    program: &tsrs_compiler::Program,
    inputs: &[SourceInput],
) -> Result<HashSet<Member>, TsTypesError> {
    let mut paths = HashMap::new();
    let mut files = Vec::new();
    let mut missing = MissingMembers::default();
    for input in inputs {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or_else(|| TsTypesError::MissingFile(program_path.clone()))?;
        missing.collect(converter, file);
        files.push(file);
        paths.insert(program_path, input.path.as_str());
    }
    let own_files = paths.keys().cloned().collect();
    let mut undefined = UndefinedMembers::new(&own_files);
    for &file in &files {
        undefined.collect(converter, file);
    }
    for &file in &files {
        undefined.collect_instances(converter, file);
    }
    for &file in &files {
        undefined.collect_deleted(converter, file);
    }
    missing.add_undefined(undefined.found());
    if missing.is_empty() {
        return Ok(HashSet::new());
    }
    for &file in &files {
        missing.collect_uses(converter, file);
    }
    if missing.has_unknown_step() {
        undefined.lack_any();
        for file in files {
            undefined.collect_deleted(converter, file);
        }
        missing.add_undefined(undefined.found());
    }
    let reached = missing.reached();
    converter.mark_missing(&reached);
    Ok(reached
        .into_iter()
        .filter_map(|(file, start)| Some(((*paths.get(&file)?).to_owned(), start)))
        .collect())
}

/// The types and the element reads [`shared_tuples`] finds.
type SharedPlaces = (HashSet<Member>, HashMap<Member, TupleRead>);

/// The tuple types written in `inputs` that have a shared value, by their
/// start, and the element reads of such tuples with another use than a plain
/// one of the element's type, by their end.
fn shared_tuples(
    converter: &mut Converter<'_>,
    program: &tsrs_compiler::Program,
    inputs: &[SourceInput],
) -> Result<SharedPlaces, TsTypesError> {
    let mut files = Vec::new();
    let mut shared = SharedTuples::default();
    for input in inputs {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or(TsTypesError::MissingFile(program_path))?;
        shared.collect(converter, file);
        if input.read_by_python {
            shared.keep_exported(converter, file);
        }
        files.push((input.path.as_str(), file));
    }
    let sources: Vec<_> = files.iter().map(|(_, file)| *file).collect();
    let reached = shared.reached(converter, &sources);
    if reached.is_empty() {
        return Ok((HashSet::new(), HashMap::new()));
    }
    converter.mark_shared(&reached);
    let mut written = HashSet::new();
    let mut reads = HashMap::new();
    for (path, file) in files {
        let place = |offset| (path.to_owned(), offset);
        written.extend(
            shared_tuples::written_at(converter, file, &reached)
                .into_iter()
                .map(place),
        );
        reads.extend(
            shared_tuples::element_reads(converter, file, &reached)
                .into_iter()
                .map(|(end, read)| (place(end), read)),
        );
    }
    Ok((written, reads))
}

/// What each file's calls take for type parameters and which keys it declares,
/// by input path.
#[derive(Default)]
struct InstantiationFacts {
    /// The type arguments of each generic call.
    instantiations: HashMap<String, FileInstantiations>,
    /// The types generic values are used at.
    generic_value_slots: HashMap<String, FileTypes>,
    /// The keys written as declared.
    declared_keys: HashMap<String, FileKeys>,
    /// The functions with a declared receiver.
    receiver_functions: HashMap<String, HashSet<SpanKey>>,
}

/// Collects the [`InstantiationFacts`] of `inputs`.
fn instantiation_facts(
    converter: &mut Converter<'_>,
    program: &tsrs_compiler::Program,
    inputs: &[SourceInput],
) -> Result<InstantiationFacts, TsTypesError> {
    let mut facts = InstantiationFacts::default();
    for input in inputs {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or_else(|| TsTypesError::MissingFile(program_path.clone()))?;
        let (calls, slots) = walk::collect_instantiations(converter, file);
        facts.instantiations.insert(input.path.clone(), calls);
        facts.generic_value_slots.insert(input.path.clone(), slots);
        facts.declared_keys.insert(
            input.path.clone(),
            walk::collect_declared_keys(converter, file),
        );
        facts.receiver_functions.insert(
            input.path.clone(),
            walk::collect_receiver_functions(converter, file),
        );
    }
    Ok(facts)
}

/// What [`prototype_owners`] finds.
type PrototypeFacts = (PrototypeOwners, BuiltInSignatures);

/// Whose prototype the members the program gives to one are read off
/// ([`TsTypeFacts::prototype_owner`]), and what the library declares of them
/// ([`TsTypeFacts::built_in_signature`]).
fn prototype_owners(
    converter: &mut Converter<'_>,
    program: &tsrs_compiler::Program,
    inputs: &[SourceInput],
) -> Result<PrototypeFacts, TsTypesError> {
    let mut files = Vec::new();
    let mut names = PrototypeNames::default();
    for input in inputs {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or(TsTypesError::MissingFile(program_path))?;
        names.collect(file);
        files.push((input.path.clone(), file));
    }
    if names.is_empty() {
        return Ok((PrototypeOwners::new(), BuiltInSignatures::new()));
    }
    let owners = files
        .into_iter()
        .map(|(path, file)| (path, collect_owners(converter, file, &names)))
        .collect();
    Ok((owners, collect_signatures(converter, &names)))
}

/// The types the published ones of `inputs` declare and do not keep.
fn unkept_types(
    inputs: &[SourceInput],
    program: &'static tsrs_compiler::Program,
) -> Result<Unkept, TsTypesError> {
    let mut paths = HashMap::new();
    let mut files = Vec::new();
    for input in inputs.iter().filter(|input| input.published) {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or_else(|| TsTypesError::MissingFile(program_path.clone()))?;
        files.push(file);
        paths.insert(program_path, input.path.as_str());
    }
    if files.is_empty() {
        return Ok(Unkept::default());
    }
    let mut checker = program.get_type_checker(&tsrs_compiler::Context::default());
    let mut converter = Converter::new(&mut checker, Spellings::Omitted);
    let unkept = contradicted_types::unkept_types(&mut converter, &files, &paths);
    drop(checker);
    Ok(unkept)
}

/// Checks and walks `program`, which was built of `inputs`; runs on the checker thread.
fn collect_facts(
    inputs: &[SourceInput],
    program: &'static tsrs_compiler::Program,
    spellings: Spellings,
) -> Result<TsTypeFacts, TsTypesError> {
    let ctx = tsrs_compiler::Context::default();
    // Diagnostics first: they check every file, and they take the checker lock
    // themselves, so they must finish before the walk holds the checker.
    let diagnostics = diagnostics::collect(program, &ctx);
    let mut checker = program.get_type_checker(&ctx);
    let mut converter = Converter::new(&mut checker, spellings);
    let mut by_span = HashMap::new();
    let mut type_nodes = HashMap::new();
    let mut evolved_types = HashMap::new();
    let mut overload_calls = HashMap::new();
    let input_paths = inputs
        .iter()
        .map(|input| (input.program_path(), input.path.as_str()))
        .collect::<HashMap<_, _>>();
    let mut consumed_instances = HashMap::new();
    for input in inputs {
        let program_path = input.program_path();
        let file = program
            .get_source_file(&program_path)
            .ok_or_else(|| TsTypesError::MissingFile(program_path.clone()))?;
        let collected = walk::collect_file_types(&mut converter, file);
        by_span.insert(input.path.clone(), collected.values);
        type_nodes.insert(input.path.clone(), collected.type_nodes);
        evolved_types.insert(input.path.clone(), collected.evolved_types);
        let mut calls = walk::collect_overload_calls(&mut converter, file, &input_paths);
        // An overload returning a generic function (`take(n): <T>(array: T)
        // => T[number][]`) is instantiated where that value is consumed: the
        // checker defers the return's type parameters to its use, so the
        // instance it takes there is the call's return.
        for (key, call) in &mut calls {
            if let Some(instance) = collected.consumed_instances.get(key) {
                call.signature.return_type = *instance;
            }
        }
        overload_calls.insert(input.path.clone(), calls);
        consumed_instances.insert(input.path.clone(), collected.consumed_instances);
    }
    // Last, over every file: asking for type arguments can make the checker
    // create types, and the order it creates them in orders its unions.
    let calls = instantiation_facts(&mut converter, program, inputs)?;
    let unchecked_parameters = unchecked_parameters(&mut converter, program, inputs)?;
    let missing_members = missing_members(&mut converter, program, inputs)?;
    let (shared_tuples, tuple_reads) = shared_tuples(&mut converter, program, inputs)?;
    let (prototype_owners, built_in_signatures) =
        prototype_owners(&mut converter, program, inputs)?;
    let reads_void_results = reads_void_results(&mut converter, program, inputs)?;
    let types = converter.finish();
    drop(checker);
    Ok(TsTypeFacts::new(types, diagnostics, by_span, type_nodes)
        .with_evolved_types(evolved_types)
        .with_overload_calls(overload_calls)
        .with_consumed_instances(consumed_instances)
        .with_instantiations(calls.instantiations)
        .with_generic_value_slots(calls.generic_value_slots)
        .with_declared_keys(calls.declared_keys)
        .with_receiver_functions(calls.receiver_functions)
        .with_unchecked_parameters(unchecked_parameters)
        .with_missing_members(missing_members)
        .with_prototype_owners(prototype_owners)
        .with_built_in_signatures(built_in_signatures)
        .with_shared_tuples(shared_tuples, tuple_reads)
        .with_void_results(reads_void_results))
}

/// Best-effort text of a thread panic payload.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "checker thread panicked".to_owned())
}
