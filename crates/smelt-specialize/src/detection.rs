//! Conservative source-graph metaprogramming detection.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::HostLanguage;

/// Source graph input used by the centralized detector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleInput {
    /// Stable source graph module key.
    pub path: String,
    /// Source language.
    pub language: HostLanguage,
    /// Source text after graph resolution.
    pub source: String,
    /// Resolved imports and re-exports by module key.
    pub dependencies: Vec<String>,
}

/// Why a module requires host-runtime specialization.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionReason {
    /// Python decorator syntax is present.
    PythonDecorator,
    /// Python metaclass syntax is present.
    PythonMetaclass,
    /// A Python descriptor or class creation hook is defined.
    PythonDefinitionHook,
    /// A top-level Python definition is assigned from a callable result.
    PythonFactoryBinding,
    /// TypeScript standard decorator syntax is present.
    TypeScriptDecorator,
    /// The module imports or re-exports a candidate module.
    DependencyPropagation {
        /// Candidate dependency that caused propagation.
        dependency: String,
    },
}

/// Detection result for one candidate module.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleDetection {
    /// Stable source graph module key.
    pub path: String,
    /// Source language.
    pub language: HostLanguage,
    /// Ordered, deduplicated reasons for candidacy.
    pub reasons: Vec<DetectionReason>,
}

/// Detects definition-time metaprogramming and propagates candidacy through
/// resolved imports and re-exports.
///
/// Detection is intentionally conservative: false positives cost one
/// specialization batch, while false negatives could silently skip observable
/// definition-time behavior.
#[must_use]
pub fn detect_specialization_modules(modules: &[ModuleInput]) -> Vec<ModuleDetection> {
    let known_paths = modules
        .iter()
        .map(|module| module.path.as_str())
        .collect::<BTreeSet<_>>();
    let mut detected = BTreeMap::<String, (HostLanguage, BTreeSet<DetectionReason>)>::new();
    let languages = modules
        .iter()
        .map(|module| (module.path.as_str(), module.language))
        .collect::<BTreeMap<_, _>>();

    for module in modules {
        let mut reasons = direct_reasons(module);
        // A factory binding is only a guess at definition-time work. A module
        // that reaches a module of the other language cannot run in its
        // language's host at all (CPython cannot import TypeScript), so its
        // bindings are ordinary runtime code, lowered as such.
        if reaches_other_language(module, modules, &languages) {
            reasons.remove(&DetectionReason::PythonFactoryBinding);
        }
        if !reasons.is_empty() {
            detected.insert(module.path.clone(), (module.language, reasons));
        }
    }

    loop {
        let candidate_paths = detected.keys().cloned().collect::<BTreeSet<_>>();
        let mut changed = false;
        for module in modules {
            for dependency in &module.dependencies {
                // Only a module of the same language runs in the same host.
                if known_paths.contains(dependency.as_str())
                    && candidate_paths.contains(dependency)
                    && languages.get(dependency.as_str()) == Some(&module.language)
                {
                    let entry = detected
                        .entry(module.path.clone())
                        .or_insert_with(|| (module.language, BTreeSet::new()));
                    changed |= entry.1.insert(DetectionReason::DependencyPropagation {
                        dependency: dependency.clone(),
                    });
                }
            }
        }
        if !changed {
            break;
        }
    }

    detected
        .into_iter()
        .map(|(path, (language, reasons))| ModuleDetection {
            path,
            language,
            reasons: reasons.into_iter().collect(),
        })
        .collect()
}

/// Whether `module`'s dependency closure holds a module of another language.
fn reaches_other_language(
    module: &ModuleInput,
    modules: &[ModuleInput],
    languages: &BTreeMap<&str, HostLanguage>,
) -> bool {
    let by_path = modules
        .iter()
        .map(|other| (other.path.as_str(), other))
        .collect::<BTreeMap<_, _>>();
    let mut pending = module
        .dependencies
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    while let Some(path) = pending.pop() {
        if !seen.insert(path) {
            continue;
        }
        if languages
            .get(path)
            .is_some_and(|language| *language != module.language)
        {
            return true;
        }
        if let Some(dependency) = by_path.get(path) {
            pending.extend(dependency.dependencies.iter().map(String::as_str));
        }
    }
    false
}

/// Finds direct language-specific metaprogramming markers.
fn direct_reasons(module: &ModuleInput) -> BTreeSet<DetectionReason> {
    match module.language {
        HostLanguage::Python => python_reasons(&module.source),
        HostLanguage::TypeScript => typescript_reasons(&module.source),
    }
}

/// Conservatively identifies Python definition-time behavior.
fn python_reasons(source: &str) -> BTreeSet<DetectionReason> {
    let mut reasons = BTreeSet::new();
    for raw_line in source.lines() {
        let line = raw_line.trim_start();
        if line.starts_with('@') {
            reasons.insert(DetectionReason::PythonDecorator);
        }
        if line.starts_with("class ") && line.contains("metaclass") && line.contains('=') {
            reasons.insert(DetectionReason::PythonMetaclass);
        }
        if line.starts_with("def __init_subclass__(")
            || line.starts_with("def __set_name__(")
            || line.starts_with("def __get__(")
            || line.starts_with("def __set__(")
        {
            reasons.insert(DetectionReason::PythonDefinitionHook);
        }
        // Only a module-level binding is exported, so the line is tested with
        // its indentation: `x = f(..)` inside a function body runs at call
        // time, not at definition time.
        if is_python_factory_binding(raw_line) {
            reasons.insert(DetectionReason::PythonFactoryBinding);
        }
    }
    reasons
}

/// The standard library's container classes whose names are lowercase: the
/// builtins and `collections`' `deque` and `defaultdict`. Constructing one
/// builds a value; it runs no definition-time code of the program's.
const PYTHON_LOWERCASE_CONTAINER_CLASSES: &[&str] = &[
    "dict",
    "list",
    "set",
    "frozenset",
    "tuple",
    "deque",
    "defaultdict",
];

/// Returns whether a Python line is a conservative exported factory binding.
fn is_python_factory_binding(line: &str) -> bool {
    if line.starts_with([' ', '\t', '#', '_']) || !line.contains('=') {
        return false;
    }
    let Some((raw_name, raw_value)) = line.split_once('=') else {
        return false;
    };
    let name = raw_name.trim();
    let value = raw_value.trim();
    let callee = value
        .split_once('(')
        .map(|(callee, _)| callee.trim())
        .unwrap_or_default();
    let class_name = callee.rsplit('.').next().unwrap_or_default();
    // A class is constructed, not a factory run: a capitalized name, or one
    // of the standard library's lowercase container classes, whose
    // construction the frontend lowers as a value.
    let constructor_like = class_name.chars().next().is_some_and(char::is_uppercase)
        || PYTHON_LOWERCASE_CONTAINER_CLASSES.contains(&class_name);
    !name.is_empty()
        && name.chars().all(|character| {
            character == '_' || character.is_ascii_alphanumeric() || character == ':'
        })
        && value.contains('(')
        && value.ends_with(')')
        && !value.starts_with(['[', '{', '('])
        && !constructor_like
}

/// Conservatively identifies TypeScript standard decorator syntax.
fn typescript_reasons(source: &str) -> BTreeSet<DetectionReason> {
    let executable = typescript_without_comments_and_strings(source);
    let has_decorator = executable.lines().any(|line| {
        line.split(['{', '}', ';']).any(|candidate| {
            let segment = candidate.trim_start();
            segment.starts_with('@')
                && segment
                    .chars()
                    .nth(1)
                    .is_some_and(|character| character == '_' || character.is_alphabetic())
        })
    });
    if has_decorator {
        BTreeSet::from([DetectionReason::TypeScriptDecorator])
    } else {
        BTreeSet::new()
    }
}

/// Replaces comments and string contents while preserving statement structure.
fn typescript_without_comments_and_strings(source: &str) -> String {
    #[derive(Clone, Copy)]
    enum LexState {
        Code,
        LineComment,
        BlockComment,
        Quoted(char),
    }

    let mut output = String::with_capacity(source.len());
    let mut state = LexState::Code;
    let mut escaped = false;
    let mut chars = source.chars().peekable();
    while let Some(character) = chars.next() {
        match state {
            LexState::Code if character == '/' && chars.peek() == Some(&'/') => {
                output.push(' ');
                output.push(' ');
                chars.next();
                state = LexState::LineComment;
            }
            LexState::Code if character == '/' && chars.peek() == Some(&'*') => {
                output.push(' ');
                output.push(' ');
                chars.next();
                state = LexState::BlockComment;
            }
            LexState::Code if matches!(character, '\'' | '"' | '`') => {
                output.push(' ');
                state = LexState::Quoted(character);
            }
            LexState::Code => output.push(character),
            LexState::LineComment if character == '\n' => {
                output.push('\n');
                state = LexState::Code;
            }
            LexState::BlockComment if character == '*' && chars.peek() == Some(&'/') => {
                output.push(' ');
                output.push(' ');
                chars.next();
                state = LexState::Code;
            }
            LexState::Quoted(quote) if !escaped && character == quote => {
                output.push(' ');
                state = LexState::Code;
            }
            LexState::Quoted(_) if !escaped && character == '\\' => {
                output.push(' ');
                escaped = true;
            }
            LexState::LineComment | LexState::BlockComment | LexState::Quoted(_) => {
                output.push(if character == '\n' { '\n' } else { ' ' });
                escaped = false;
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(
        path: &str,
        language: HostLanguage,
        source: &str,
        dependencies: &[&str],
    ) -> ModuleInput {
        ModuleInput {
            path: path.to_owned(),
            language,
            source: source.to_owned(),
            dependencies: dependencies.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn detects_python_definition_hooks_and_propagates_dependents() -> Result<(), String> {
        let modules = vec![
            module(
                "models.py",
                HostLanguage::Python,
                "class Field:\n    def __set_name__(self, owner, name): pass",
                &[],
            ),
            module(
                "api.py",
                HostLanguage::Python,
                "from models import Field",
                &["models.py"],
            ),
        ];
        let detected = detect_specialization_modules(&modules);
        if detected.len() != 2 {
            return Err("candidate imports did not propagate".to_owned());
        }
        let api = detected
            .iter()
            .find(|detection| detection.path == "api.py")
            .ok_or_else(|| "api.py was not detected".to_owned())?;
        if !api.reasons.iter().any(|reason| {
            matches!(
                reason,
                DetectionReason::DependencyPropagation { dependency } if dependency == "models.py"
            )
        }) {
            return Err("the propagated dependency was not recorded".to_owned());
        }
        Ok(())
    }

    /// A Python factory binding over a TypeScript import is runtime code: the
    /// module cannot run in `CPython`, so it is no candidate; and a decorated
    /// TypeScript module makes no Python importer a candidate.
    #[test]
    fn modules_reaching_the_other_language_are_not_factory_candidates() {
        let modules = vec![
            module(
                "seq.ts",
                HostLanguage::TypeScript,
                "@sealed class A {}\nexport function first<T>(xs: T[]): T { return xs[0]; }",
                &[],
            ),
            module(
                "main.py",
                HostLanguage::Python,
                "from seq import first\nx = first([1])\n",
                &["seq.ts"],
            ),
            module("plain.py", HostLanguage::Python, "y = compute()\n", &[]),
        ];
        let detected = detect_specialization_modules(&modules);
        let paths = detected
            .iter()
            .map(|detection| detection.path.as_str())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["plain.py", "seq.ts"], "{detected:?}");
    }

    #[test]
    fn detects_typescript_member_decorators() -> Result<(), String> {
        let detected = detect_specialization_modules(&[module(
            "model.ts",
            HostLanguage::TypeScript,
            "class Model {\n  @bound accessor value = 1;\n}",
            &[],
        )]);
        let model = detected
            .first()
            .ok_or_else(|| "model.ts was not detected".to_owned())?;
        if model.reasons != vec![DetectionReason::TypeScriptDecorator] {
            return Err("standard member decorators were not detected".to_owned());
        }
        Ok(())
    }

    #[test]
    fn ignores_typescript_doc_tags_and_string_at_signs() {
        let detected = detect_specialization_modules(&[module(
            "plain.ts",
            HostLanguage::TypeScript,
            "/** @deprecated use next */\nexport const email = \"user@example.com\";\n",
            &[],
        )]);
        assert!(
            detected.is_empty(),
            "comments and strings must not trigger decorator specialization"
        );
    }

    #[test]
    fn detects_same_line_typescript_member_decorators() {
        let detected = detect_specialization_modules(&[module(
            "model.ts",
            HostLanguage::TypeScript,
            "class Model { @bound method(): void {} }",
            &[],
        )]);
        assert_eq!(detected.len(), 1);
    }

    #[test]
    fn ignores_ordinary_undecorated_modules() {
        let detected = detect_specialization_modules(&[module(
            "plain.py",
            HostLanguage::Python,
            "def add(a: int, b: int) -> int:\n    return a + b",
            &[],
        )]);
        assert!(
            detected.is_empty(),
            "ordinary modules must avoid host startup"
        );
    }

    #[test]
    fn ignores_ordinary_python_class_instances() {
        let detected = detect_specialization_modules(&[module(
            "plain.py",
            HostLanguage::Python,
            "class Value:\n    pass\n\nVALUE = Value()\n",
            &[],
        )]);
        assert!(
            detected.is_empty(),
            "ordinary class construction is not a factory binding"
        );
    }

    /// A standard-library container built at module level (`queue =
    /// deque()`, `groups = collections.defaultdict(list)`) is a value the
    /// frontend lowers, not definition-time code.
    #[test]
    fn a_lowercase_container_construction_is_not_a_factory_binding() {
        let detected = detect_specialization_modules(&[module(
            "main.py",
            HostLanguage::Python,
            "import collections\nfrom collections import deque\nqueue = deque()\ngroups = collections.defaultdict(list)\n",
            &[],
        )]);
        assert!(
            detected.is_empty(),
            "container construction is not a factory binding"
        );
    }

    /// A call bound inside a function body runs when the function is called,
    /// so it never makes the module a candidate; the same binding at module
    /// level still does.
    #[test]
    fn a_call_bound_inside_a_function_is_not_a_factory_binding() {
        let indented = detect_specialization_modules(&[module(
            "main.py",
            HostLanguage::Python,
            "async def main() -> None:\n    results = await gather(work(2), work(3))\n",
            &[],
        )]);
        assert!(
            indented.is_empty(),
            "a body-local binding must not start the host"
        );
        let top_level = detect_specialization_modules(&[module(
            "main.py",
            HostLanguage::Python,
            "handler = make_handler(config)\n",
            &[],
        )]);
        assert_eq!(
            top_level.len(),
            1,
            "a module-level factory binding is still a candidate"
        );
    }
}
