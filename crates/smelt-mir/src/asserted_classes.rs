//! Whether a program says what class a value is of, where no test found it.
//!
//! ```ts
//! if (e instanceof RangeError) use(e.message);   // tested
//! use((e as RangeError).message);                // asserted
//! ```
//!
//! Lowering converts `e` the same way in both. Every run that comes to the first passed
//! the test and wrote `e` nowhere since ([`crate::branch_facts`]), so `e` is what the
//! type says. A local that a closure can write is never known.
//!
//! The rule is proved in `AnTT` (`found_sound` in `proofs/src/Presence.antt`).

use std::collections::HashSet;

use smelt_hir::{Symbol, TypeId};

use crate::branch_facts::{At, BranchFacts, Known, Test};
use crate::opt::shared_locals::SharedLocals;
use crate::{Callee, LocalId, Mir, MirBody, Operand, Rvalue, Terminator};

/// The locals a test found to be of the class asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Found(HashSet<LocalId>);

impl Known for Found {
    fn forget(&mut self, local: LocalId) {
        self.0.remove(&local);
    }

    fn add(&mut self, more: &Self) {
        self.0.extend(&more.0);
    }

    fn meet(&mut self, other: &Self) {
        self.0.retain(|local| other.0.contains(local));
    }
}

/// The `instanceof` tests of one body that find a value to be of the class.
struct ClassTests<'own> {
    /// Whether an instance of this class is one of the class asked about.
    is_class: &'own dyn Fn(Symbol) -> bool,
    /// The locals a closure can write.
    written_elsewhere: Option<&'own HashSet<LocalId>>,
}

impl<'mir> Test<'mir> for ClassTests<'_> {
    type Known = Found;

    fn proves(&self, value: &'mir Rvalue, outcome: bool) -> Option<Found> {
        let Rvalue::InstanceOf {
            value: tested,
            class,
            rebound: false,
        } = value
        else {
            return None;
        };
        let local = tested.local().filter(|local| {
            !(self.written_elsewhere).is_some_and(|written| written.contains(local))
        })?;
        (outcome && (self.is_class)(*class)).then(|| Found(HashSet::from([local])))
    }
}

/// Which conversions are asked about: by the body, the value and the type it is
/// converted to.
type Asked<'own> = dyn Fn(MirBody<'_>, &Operand, TypeId) -> bool + 'own;

/// Whether `mir` converts a value without a static type that no `instanceof` found to
/// be of a class `is_class` accepts. `is_asked` picks the conversions.
#[must_use]
pub fn asserts_class(mir: &Mir, is_asked: &Asked<'_>, is_class: &dyn Fn(Symbol) -> bool) -> bool {
    let mut shared = None;
    mir.bodies().any(|body| {
        // The local such a conversion takes the value of, where it is one.
        let asked = |computed: &Rvalue| {
            let Rvalue::UnknownCast { value, target } = computed else {
                return None;
            };
            is_asked(body, value, *target).then(|| value.local())
        };
        if !(body.blocks.iter())
            .flat_map(crate::BasicBlock::values)
            .any(|value| asked(value).is_some())
        {
            return false;
        }
        let tests = ClassTests {
            is_class,
            written_elsewhere: shared
                .get_or_insert_with(|| SharedLocals::of(mir))
                .of_body(body.owner),
        };
        let known = BranchFacts::of(body, tests);
        let mut is_asserted = false;
        for block in body.blocks {
            known.walk(block, &mut |at, found| {
                let value = match at {
                    At::Statement(statement) => statement.value(),
                    At::End(Terminator::Call {
                        callee: Callee::Op(value, _),
                        ..
                    }) => Some(value.as_ref()),
                    At::End(_) => None,
                };
                is_asserted |= value
                    .and_then(asked)
                    .is_some_and(|local| !local.is_some_and(|cast| found.0.contains(&cast)));
            });
        }
        is_asserted
    })
}

#[cfg(test)]
mod tests {
    use crate::testing::optimized;
    use smelt_hir::Type;

    /// Whether `f`, whose body is `body`, asserts `e` to be an error.
    fn asserts(body: &str) -> bool {
        let mir = optimized(&format!(
            "function text(e: Error): string {{ return e.message; }}\n\
             function f(e: unknown, other: unknown): string {{ {body} return ''; }}\n\
             console.log(f(new Error('x'), 1));"
        ));
        let named = |class| {
            mir.symbols
                .get(class)
                .is_some_and(|name| name.ends_with("Error"))
        };
        super::asserts_class(
            &mir,
            &|_, _, target| matches!(mir.types.get(target), Some(Type::Class { name, .. }) if named(*name)),
            &named,
        )
    }

    /// A case: the steps of a run before it uses `e` as an `Error`.
    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        steps: Vec<Step>,
        answer: String,
    }

    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Step {
        Tested(String, bool),
        Other(String),
    }

    #[test]
    fn the_rule_answers_the_shared_cases() -> Result<(), Box<dyn std::error::Error>> {
        let file = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../proofs/cases/found.json"
        ));
        let mut file: serde_json::Value = serde_json::from_str(file)?;
        let cases: Vec<Case> = serde_json::from_value(file["cases"].take())?;
        assert!(!cases.is_empty());
        for case in cases {
            let mut body = String::new();
            for step in &case.steps {
                body += &match step {
                    Step::Tested(class, true) => {
                        format!("if (!(e instanceof {class})) return ''; ")
                    }
                    Step::Tested(class, false) => format!("if (e instanceof {class}) return ''; "),
                    Step::Other(step) if step == "called" => {
                        "const write = () => { e = other; }; write(); ".to_owned()
                    }
                    Step::Other(_) => "e = other; ".to_owned(),
                };
            }
            body += "return text(e as Error);";
            let is_found = case.answer == "found";
            assert_eq!(!asserts(&body), is_found, "{}: {body}", case.name);
        }
        Ok(())
    }

    #[test]
    fn a_tested_value_is_not_asserted() {
        assert!(!asserts("if (e instanceof Error) return e.message;"));
        assert!(!asserts(
            "if (!(e instanceof Error)) return ''; return e.message;"
        ));
        assert!(!asserts(
            "return e instanceof Error && other === 1 ? e.message : '';"
        ));
    }

    #[test]
    fn any_other_value_is() {
        // A value is converted where it goes to a slot of the class; `(e as Error).message`
        // is read off it as it is.
        assert!(asserts("return text(e as Error);"));
        assert!(asserts(
            "if (other instanceof Error) { return text(e as Error); }"
        ));
        assert!(asserts(
            "if (!(e instanceof Error)) { return text(e as Error); }"
        ));
        assert!(asserts(
            "if (e instanceof Error) { e = other; return text(e as Error); }"
        ));
        assert!(asserts(
            "if (e instanceof Error || other === 1) { return text(e as Error); }"
        ));
    }
}
