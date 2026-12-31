//! Conservative source-graph metaprogramming detection.

use std::collections::{BTreeMap, BTreeSet};

use oxc::allocator::Allocator;
use oxc::ast::ast::{Class, ClassElement, Decorator, MethodDefinition, MethodDefinitionKind};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::Parser;
use oxc::span::SourceType;
use oxc::syntax::scope::ScopeFlags;
use serde::{Deserialize, Serialize};

use crate::HostLanguage;

/// Whether the checker knows that a decorator returns nothing.
type AnswersNothing<'s> = dyn Fn(&Decorator<'_>) -> bool + 's;

/// The same of the decorator at a place of a module: the module's key, the
/// decorator's start and its end.
type AnswersNothingAt<'s> = dyn Fn(&str, u32, u32) -> bool + 's;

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

impl ModuleDetection {
    /// Whether nothing of the module is known to run at definition time: a
    /// binding calls a function that may be a factory, or a module it imports
    /// has such a binding.
    #[must_use]
    pub fn is_a_guess(&self) -> bool {
        self.reasons.iter().all(|reason| {
            matches!(
                reason,
                DetectionReason::PythonFactoryBinding
                    | DetectionReason::DependencyPropagation { .. }
            )
        })
    }
}

/// Detects definition-time metaprogramming and propagates candidacy through
/// resolved imports and re-exports.
///
/// Detection is intentionally conservative: false positives cost one
/// specialization batch, while false negatives could silently skip observable
/// definition-time behavior.
///
/// `answers_nothing` says whether the checker knows that the decorator at a place
/// of a module, its start and its end, returns nothing.
#[must_use]
pub fn detect_specialization_modules(
    modules: &[ModuleInput],
    answers_nothing: &AnswersNothingAt<'_>,
) -> Vec<ModuleDetection> {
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
        let mut reasons = direct_reasons(module, answers_nothing);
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
fn direct_reasons(
    module: &ModuleInput,
    answers_nothing: &AnswersNothingAt<'_>,
) -> BTreeSet<DetectionReason> {
    match module.language {
        HostLanguage::Python => python_reasons(&module.source),
        HostLanguage::TypeScript => typescript_reasons(&module.source, &|decorator| {
            answers_nothing(&module.path, decorator.span.start, decorator.span.end)
        }),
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
        .map_or_default(|(callee, _)| callee.trim());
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

/// Whether the TypeScript module `source` has a decorator. One that does not parse
/// has none: the frontend refuses it.
fn typescript_reasons(
    source: &str,
    answers_nothing: &AnswersNothing<'_>,
) -> BTreeSet<DetectionReason> {
    if !source.contains('@') {
        return BTreeSet::new();
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();
    let mut decorators = Decorators {
        answers_nothing,
        found: false,
    };
    decorators.visit_program(&parsed.program);
    decorators
        .found
        .then_some(DetectionReason::TypeScriptDecorator)
        .into_iter()
        .collect()
}

/// The visitor of [`typescript_reasons`].
struct Decorators<'s> {
    /// Whether a decorator returns nothing.
    answers_nothing: &'s AnswersNothing<'s>,
    /// Whether one was met.
    found: bool,
}

/// Whether the program itself calls the decorators of `class`, where the class is
/// evaluated.
///
/// A decorator of the class itself has to return nothing, which `answers_nothing`
/// says: what another returns takes the place of the class.
///
/// The frontend writes such a class as one that makes the calls
/// (`smelt_frontend_ts`, `lowering/decorators.rs`), so nothing of it is left to
/// run while the program is built. One class is never half of each.
#[must_use]
pub fn calls_decorators_in_place(class: &Class<'_>, answers_nothing: &AnswersNothing<'_>) -> bool {
    class.id.is_some()
        && class.decorators.iter().all(answers_nothing)
        && has_decorators(class)
        && class.body.body.iter().all(|element| match element {
            ClassElement::MethodDefinition(method) => {
                !decorates_a_parameter(method)
                    && (method.decorators.is_empty()
                        || method.kind != MethodDefinitionKind::Constructor
                            && method.value.body.is_some())
            }
            ClassElement::PropertyDefinition(_)
            | ClassElement::AccessorProperty(_)
            | ClassElement::StaticBlock(_)
            | ClassElement::TSIndexSignature(_) => true,
        })
}

/// Whether `class` or a member of it has a decorator.
#[must_use]
pub fn has_decorators(class: &Class<'_>) -> bool {
    !class.decorators.is_empty()
        || class.body.body.iter().any(|element| match element {
            ClassElement::MethodDefinition(method) => {
                !method.decorators.is_empty() || decorates_a_parameter(method)
            }
            ClassElement::PropertyDefinition(property) => !property.decorators.is_empty(),
            ClassElement::AccessorProperty(accessor) => !accessor.decorators.is_empty(),
            ClassElement::StaticBlock(_) | ClassElement::TSIndexSignature(_) => false,
        })
}

/// Whether `method` has a decorator on a parameter.
fn decorates_a_parameter(method: &MethodDefinition<'_>) -> bool {
    let parameters = &method.value.params.items;
    parameters
        .iter()
        .any(|parameter| !parameter.decorators.is_empty())
}

impl<'a> Visit<'a> for Decorators<'_> {
    fn visit_class(&mut self, class: &Class<'a>) {
        if calls_decorators_in_place(class, self.answers_nothing) {
            // What the members hold is read all the same.
            for element in &class.body.body {
                match element {
                    ClassElement::MethodDefinition(method) => {
                        self.visit_function(&method.value, ScopeFlags::Function);
                    }
                    ClassElement::PropertyDefinition(field) => {
                        field
                            .value
                            .iter()
                            .for_each(|value| self.visit_expression(value));
                    }
                    ClassElement::AccessorProperty(accessor) => {
                        accessor
                            .value
                            .iter()
                            .for_each(|value| self.visit_expression(value));
                    }
                    ClassElement::StaticBlock(_) | ClassElement::TSIndexSignature(_) => {
                        self.visit_class_element(element);
                    }
                }
            }
        } else {
            walk::walk_class(self, class);
        }
    }

    fn visit_decorator(&mut self, _: &Decorator<'a>) {
        self.found = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is detected where the checker knows nothing of the decorators.
    fn detect(modules: &[ModuleInput]) -> Vec<ModuleDetection> {
        detect_specialization_modules(modules, &|_, _, _| false)
    }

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
        let detected = detect(&modules);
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
        let detected = detect(&modules);
        let paths = detected
            .iter()
            .map(|detection| detection.path.as_str())
            .collect::<Vec<_>>();
        assert_eq!(paths, ["plain.py", "seq.ts"], "{detected:?}");
    }

    #[test]
    fn detects_typescript_parameter_decorators() -> Result<(), String> {
        let detected = detect(&[module(
            "model.ts",
            HostLanguage::TypeScript,
            "class Model {\n  constructor(@bound value: number) {}\n}",
            &[],
        )]);
        let model = detected
            .first()
            .ok_or_else(|| "model.ts was not detected".to_owned())?;
        if model.reasons != vec![DetectionReason::TypeScriptDecorator] {
            return Err("parameter decorators were not detected".to_owned());
        }
        Ok(())
    }

    #[test]
    fn ignores_typescript_doc_tags_and_string_at_signs() {
        let detected = detect(&[module(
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

    /// A quote in a regular expression opens no text, and one in a `${..}`
    /// closes none: what follows is read for what it is.
    #[test]
    fn an_at_sign_is_a_decorator_only_where_the_syntax_says_so() {
        let is_detected = |source: &str| {
            !detect(&[module("main.ts", HostLanguage::TypeScript, source, &[])]).is_empty()
        };
        assert!(!is_detected(
            "const quote = /['\"]/;\nconst at = '\\\n@name';\n"
        ));
        assert!(!is_detected("const text = `${`a`}\n@name`;\n"));
        assert!(is_detected("const quote = /['\"]/;\n@sealed class A {}\n"));
        assert!(is_detected("const half = 4 / 2; @bound class A {} // '/"));
        assert!(is_detected(
            "class A { constructor(@inject private a: string) {} }"
        ));
    }

    #[test]
    fn detects_same_line_typescript_class_decorators() {
        let detected = detect(&[module(
            "model.ts",
            HostLanguage::TypeScript,
            "@bound class Model { held = 1 }",
            &[],
        )]);
        assert_eq!(detected.len(), 1);
    }

    /// The program calls the decorators of a class that has them on its members
    /// alone. One of the class itself or of a parameter, and one inside a method,
    /// leaves the class to the run at build time.
    #[test]
    fn decorators_on_members_alone_run_with_the_program() {
        let is_detected = |source: &str| {
            !detect(&[module("model.ts", HostLanguage::TypeScript, source, &[])]).is_empty()
        };
        for source in [
            "class A { @bound go() {} }",
            "class A { held = 1; @bound static go() {} @bound #own() {} }",
            "class A { @bound go() {} @bound held = 1 }",
            "class A { @bound accessor held = 1; accessor plain = 2; }",
            "class A { @bound get held() { return 1; } @bound set held(v) {} }",
        ] {
            assert!(!is_detected(source), "{source}");
        }
        for source in [
            "@sealed class A { @bound go() {} }",
            "@sealed class A { @bound held = 1 }",
            "class A { @bound held = 1; go(@inject held: string) {} }",
            "class A { @bound held = class { @sealed go() { @sealed class B {} } } }",
            "class A { @bound go(@inject held: string) {} }",
            "class A { @bound go() { @sealed class B {} } }",
            "const A = class { @bound go() {} };",
        ] {
            assert!(is_detected(source), "{source}");
        }
    }

    /// A decorator of the class itself is called by the program when the checker says
    /// that it returns nothing, and only when all of the class do.
    #[test]
    fn decorators_that_return_nothing_run_with_the_program() {
        let is_detected = |source: &str| {
            let returns_nothing = |_: &str, start: u32, end: u32| {
                let place = |offset| usize::try_from(offset).expect("a small source");
                source
                    .get(place(start)..place(end))
                    .is_some_and(|decorator| decorator.starts_with("@noted"))
            };
            let inputs = [module("model.ts", HostLanguage::TypeScript, source, &[])];
            !detect_specialization_modules(&inputs, &returns_nothing).is_empty()
        };
        for source in [
            "@noted class A {}",
            "@noted() @noted class A { @bound go() {} }",
        ] {
            assert!(!is_detected(source), "{source}");
        }
        for source in [
            "@noted @sealed class A {}",
            "@noted class A { go(@inject held: string) {} }",
            "export default @noted class {}",
        ] {
            assert!(is_detected(source), "{source}");
        }
    }

    #[test]
    fn ignores_ordinary_undecorated_modules() {
        let detected = detect(&[module(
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
        let detected = detect(&[module(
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
        let detected = detect(&[module(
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
        let indented = detect(&[module(
            "main.py",
            HostLanguage::Python,
            "async def main() -> None:\n    results = await gather(work(2), work(3))\n",
            &[],
        )]);
        assert!(
            indented.is_empty(),
            "a body-local binding must not start the host"
        );
        let top_level = detect(&[module(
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
