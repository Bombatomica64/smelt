//! The shared cases of `proofs/cases/called.json`, which `AnTT` runs on the model that
//! `proofs/src/Called.antt` proves right. Each is written as a TypeScript program here.

use std::collections::BTreeMap;

use serde_json::Value;
use smelt_frontend_ts::{HirCtx, to_hir};
use smelt_hir::FileId;

use super::*;

/// The strings of the JSON list `list`.
fn words(list: &Value) -> Vec<&str> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// The facts of a case, each as its words.
fn facts_of(case: &Value) -> Vec<Vec<&str>> {
    case["facts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(words)
        .collect()
}

/// A case as a program.
struct CaseProgram<'c> {
    /// Its facts.
    facts: Vec<Vec<&'c str>>,
    /// The functions that count their arguments.
    counting: Vec<&'c str>,
    /// What a closure captures, where the case asks about that.
    taken: Option<String>,
}

/// The expression of the source `ask`, read in `run`.
fn read_of(ask: &Value) -> Option<String> {
    if let Some(inner) = ask.get("answer") {
        return Some(format!("{}()", read_of(inner)?));
    }
    let slot = ask["slot"].as_str()?;
    Some(format!("{slot}.{slot}"))
}

impl CaseProgram<'_> {
    /// The parameters and the body of the function `name`.
    fn function(&self, name: &str) -> (String, String) {
        if self.counting.contains(&name) {
            return (
                "...given: (string | number | undefined)[]".into(),
                "return given.length;".into(),
            );
        }
        let mut body = String::new();
        for fact in &self.facts {
            match fact.as_slice() {
                ["returns", from, inner] if *from == name => {
                    let made = self.arrow(inner);
                    body.push_str(&format!("if (flags.pop()) return {made}; "));
                }
                ["unsaid", from] if *from == name => {
                    body.push_str("if (flags.pop()) return kept[0]; ");
                }
                _ => {}
            }
        }
        if body.is_empty() {
            return (
                "text: string, times?: number".into(),
                format!("return text + '{name}' + String(times);"),
            );
        }
        // The last way out needs no test, and leaves no end without an answer.
        if let Some(last) = body.rfind("if (flags.pop()) ") {
            body.replace_range(last..last + "if (flags.pop()) ".len(), "");
        }
        (String::new(), body)
    }

    /// The function `name` as an arrow.
    fn arrow(&self, name: &str) -> String {
        let (params, body) = self.function(name);
        format!("({params}) => {{ {body} }}")
    }

    /// Whether some function answers functions, and `name` is one.
    fn is_maker(&self, name: &str) -> bool {
        self.facts.iter().any(
            |fact| matches!(fact.as_slice(), ["returns" | "unsaid", from, ..] if *from == name),
        )
    }

    /// The source: a class for each slot that is stored into, one more for each
    /// method and getter, below the one before, and the statements that store.
    fn text(&self) -> String {
        let mut parts = Parts::default();
        for (at, fact) in self.facts.iter().enumerate() {
            match fact.as_slice() {
                ["store", slot, name] => parts.store(slot, self.arrow(name), self.is_maker(name)),
                ["keep", slot, from] => parts.assign(slot, &format!("{from}.{from}")),
                ["other", slot] => parts.assign(slot, "kept[0]!"),
                ["untyped", slot] => {
                    parts
                        .stores
                        .push(format!("put({slot}, flags.join(''), kept);"));
                }
                ["method", slot, name] => {
                    parts.member(at, slot, slot, "string | number", self.function(name));
                }
                ["getter", slot, name] => {
                    parts.member(at, slot, &format!("get {slot}"), "Say", self.function(name));
                }
                _ => {}
            }
        }
        let makers = ["make", "build"]
            .into_iter()
            .filter(|name| self.is_maker(name));
        let functions = makers.map(|name| {
            let (_, body) = self.function(name);
            format!("export function {name}(): Say {{ {body} }}")
        });
        parts.classes.extend(functions);
        if let Some(read) = &self.taken {
            let capture = format!("const taken = {read}; const later = () => taken('text');");
            parts.stores.insert(0, capture);
            parts.stores.push("later();".into());
        }
        parts.text()
    }
}

/// The parts of a case's program.
#[derive(Default)]
struct Parts<'c> {
    /// The field of each slot that is stored into.
    fields: BTreeMap<&'c str, String>,
    /// The last class with a method or a getter of the slot's name.
    below: BTreeMap<&'c str, String>,
    /// The classes and functions.
    classes: Vec<String>,
    /// The statements.
    stores: Vec<String>,
}

impl<'c> Parts<'c> {
    /// `value` goes into `slot`.
    fn assign(&mut self, slot: &str, value: &str) {
        self.stores.push(format!("{slot}.{slot} = {value};"));
    }

    /// The function `made` goes into `slot`, which holds functions that answer
    /// functions where `is_maker`. The first is the field's initializer.
    fn store(&mut self, slot: &'c str, made: String, is_maker: bool) {
        if self.fields.contains_key(slot) {
            self.assign(slot, &made);
            return;
        }
        let ty = if is_maker { "() => Say" } else { "Say" };
        self.fields.insert(slot, format!("{slot}: {ty} = {made};"));
    }

    /// One more class with the member `key` of the slot's name.
    fn member(
        &mut self,
        at: usize,
        slot: &'c str,
        key: &str,
        answer: &str,
        (params, body): (String, String),
    ) {
        let base = self.below.insert(slot, format!("Named{at}"));
        let extends = base.map_or_else(String::new, |name| format!(" extends {name}"));
        self.classes.push(format!(
            "export class Named{at}{extends} {{ {key}({params}): {answer} {{ {body} }} }}"
        ));
    }

    /// The program. `run` has a parameter for each slot, with an object that has
    /// it.
    fn text(mut self) -> String {
        let mut params = vec!["kept: Say[]".to_owned(), "flags: boolean[]".to_owned()];
        for (slot, field) in &self.fields {
            self.classes
                .push(format!("export class Holder_{slot} {{ {field} }}"));
            params.push(format!("{slot}: Holder_{slot}"));
        }
        for (slot, class) in &self.below {
            if !self.fields.contains_key(slot) {
                params.push(format!("{slot}: {class}"));
            }
        }
        format!(
            "type Say = (text: string, times?: number) => string | number;\n\
             const flags: boolean[] = [];\nconst kept: Say[] = [];\n\
             function put(o: any, k: string, v: unknown): void {{ o[k] = v; }}\n\
             {}\nexport function run({}): void {{\n{}\n}}\n",
            self.classes.join("\n"),
            params.join(", "),
            self.stores.join("\n")
        )
    }
}

/// Where the value that a case asks about comes from.
fn asked(mir: &Mir, ask: &Value) -> Option<HeldFunction> {
    if let Some(inner) = ask.get("answer") {
        return Some(HeldFunction::Answer(Box::new(asked(mir, inner)?)));
    }
    if ask.get("taken").is_some() {
        return mir.closures.iter().find_map(|closure| {
            let mut captures = closure.captures.iter();
            let taken =
                captures.find(|capture| mir.symbols.get(capture.symbol) == Some("taken"))?;
            Some(HeldFunction::Captured(closure.id, taken.target_local?))
        });
    }
    if let Some(name) = ask["body"].as_str() {
        let found = mir.functions.iter().find(|function| {
            mir.symbols.get(function.name) == Some(name)
                && !matches!(function.origin, HirOrigin::ClassMethod { .. })
        })?;
        return Some(HeldFunction::Body(BodyOwner::Function(found.id)));
    }
    let slot = ask["slot"].as_str()?;
    // The receiver is the parameter of `run` that has the slot's name.
    let run = mir
        .functions
        .iter()
        .find(|function| mir.symbols.get(function.name) == Some("run"))?;
    let of_slot = |local: &LocalId| {
        run.locals.get(local.index()).filter(|decl| {
            matches!(decl.kind, smelt_mir::LocalKind::Param { symbol: Some(name) } | smelt_mir::LocalKind::UserBinding(name)
                if mir.symbols.get(name) == Some(slot))
        })
    };
    let receiver = run.params.iter().find_map(of_slot)?.ty;
    let mut names = mir.classes.iter().flat_map(|class| {
        let methods = class.methods.iter().filter_map(|id| {
            let origin = mir.function(*id)?.origin;
            if let HirOrigin::ClassMethod { method, .. } = origin {
                Some(method)
            } else {
                None
            }
        });
        let getters = class.descriptors.iter().map(|descriptor| descriptor.name);
        let fields = class.fields.iter().map(|field| field.name);
        methods.chain(getters).chain(fields)
    });
    let field = names.find(|name| mir.symbols.get(*name) == Some(slot))?;
    Some(HeldFunction::Field { receiver, field })
}

/// What the program `text` answers to `ask`.
fn answer_of(text: &str, ask: &Value) -> Option<&'static str> {
    let mut ctx = HirCtx::new();
    let read = to_hir(text, FileId(0), &mut ctx);
    assert!(read.is_ok(), "{read:?}\n{text}");
    let mir = smelt_mir::lower_hir(&ctx.krate).ok()?;
    let held = asked(&mir, ask)?;
    let typed = SlotFunctions::of(&mir, &crate::structural_views::StructuralViews::default())
        .only_holds(&mir, &held, |body| body.rest.is_none());
    Some(if typed { "typed" } else { "whole" })
}

#[test]
fn a_called_value_is_one_of_those_its_proof_says() {
    let cases: Value =
        serde_json::from_str(include_str!("../../../../../proofs/cases/called.json"))
            .unwrap_or_default();
    let mut answers = HashSet::new();
    let mut wrong = Vec::new();
    for case in cases["cases"].as_array().into_iter().flatten() {
        let program = CaseProgram {
            facts: facts_of(case),
            counting: words(&case["counting"]),
            taken: case["ask"].get("taken").and_then(read_of),
        }
        .text();
        let answer = answer_of(&program, &case["ask"]);
        if case["answer"].as_str() != answer {
            wrong.push(format!("{}: {answer:?}\n{program}", case["name"]));
        }
        answers.extend(answer);
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(answers, HashSet::from(["typed", "whole"]));
}
