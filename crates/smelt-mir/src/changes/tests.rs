//! That the analyses which name operations one by one name all they should, and the shared
//! cases of `proofs/cases/changes.json`, on which `AnTT` decides what each step keeps.

use serde_json::{Value, json};

use super::{Change, Target};
use crate::stray_properties::PropertyKey;
use crate::{
    BlockId, BuiltinFn, Callee, Constant, ExceptionHandler, IndexKind, LocalId, Operand, Place,
    Rvalue, Statement, Terminator,
};

/// The cases, as `AnTT` reads them.
const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../proofs/cases/changes.json"
));

/// Generates the names of the operations, each with those of its facts.
macro_rules! define_operations {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        /// Every operation of the table, and the names of its facts.
        const OPERATIONS: &[(&str, &[&str])] = &[$((stringify!($name), &[$(stringify!($fact)),*])),*];
    };
}

smelt_hir::for_each_op!(define_operations);

/// The operations that `is_meant` picks and `source` does not name.
fn not_named(source: &str, is_meant: impl Fn(&str, &[&str]) -> bool) -> Vec<&'static str> {
    let names = OPERATIONS
        .iter()
        .filter(|(name, facts)| is_meant(name, facts));
    names
        .map(|(name, _)| *name)
        .filter(|name| !source.contains(&format!("Rvalue::{name} {{")))
        .collect()
}

#[test]
fn every_write_says_how_a_frozen_object_takes_it() {
    let source = include_str!("../lower/passes/frozen_writes.rs");
    let missing = not_named(source, |_, facts| facts.contains(&"mutates"));
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn every_operation_on_a_dynamic_value_says_what_it_does_to_it() {
    let source = include_str!("../seen_at.rs");
    let missing = not_named(source, |name, _| {
        name.starts_with("PyValue") || name == "PyCallBinding"
    });
    assert_eq!(missing, Vec::<&str>::new());
}

/// A read of the local `index`.
const fn local(index: u32) -> Operand {
    Operand::Copy(Place::Local(LocalId(index)))
}

/// What `statement` changes.
fn changes(statement: &Statement) -> Vec<Change<'_>> {
    let mut found = Vec::new();
    statement.changes(|change| found.push(change));
    found
}

#[test]
fn an_operation_names_the_property_it_writes() {
    let statement = Statement::Assign {
        dest: LocalId(0),
        value: Rvalue::DictRemoveKey {
            dict: local(1),
            key: Operand::Const(Constant::String("done".to_owned())),
        },
    };
    assert_eq!(
        changes(&statement),
        [
            Change::Property(
                Target::Local(LocalId(1)),
                PropertyKey::Named(&"done".to_owned())
            ),
            Change::Variable(LocalId(0)),
        ]
    );
}

#[test]
fn a_call_changes_its_answer_and_what_its_handler_catches() {
    let call = |callee, args| Terminator::Call {
        callee,
        args,
        dest: LocalId(0),
        target: BlockId(1),
        unwind: Some(ExceptionHandler {
            catch_block: BlockId(2),
            exception_local: Some(LocalId(3)),
        }),
    };
    let found = |terminator: &Terminator| {
        let mut all = Vec::new();
        terminator.changes(|change| all.extend(change.written_local()));
        all
    };
    let pushed = Rvalue::ListPush {
        list: local(4),
        item: local(5),
    };
    assert_eq!(
        found(&call(Callee::Op(Box::new(pushed), None), Vec::new())),
        [LocalId(4), LocalId(0), LocalId(3)]
    );
    assert_eq!(
        found(&call(
            Callee::Builtin(BuiltinFn::ErasedListWriteBack),
            vec![local(4)]
        )),
        [LocalId(4), LocalId(0), LocalId(3)]
    );
}

/// The key that the cases call 3.
fn done() -> Operand {
    Operand::Const(Constant::String("done".to_owned()))
}

/// A store under `key` into the object that the variable 1 holds.
fn store(key: Operand) -> Statement {
    Statement::AssignPlace {
        place: Place::Index {
            base: LocalId(1),
            index: Box::new(key),
            kind: IndexKind::Element,
        },
        value: Rvalue::Use(local(5)),
    }
}

/// What the step `name` of a case changes, as the cases say it. An operation answers in
/// the variable 0, and a handler catches in the variable 4.
fn step(name: &str) -> Result<Vec<Value>, String> {
    let assign = |value| {
        Ok(Statement::Assign {
            dest: LocalId(0),
            value,
        })
    };
    let unwind = Some(ExceptionHandler {
        catch_block: BlockId(2),
        exception_local: Some(LocalId(4)),
    });
    let call = |callee, args| {
        Err(Terminator::Call {
            callee,
            args,
            dest: LocalId(0),
            target: BlockId(1),
            unwind,
        })
    };
    let found: Result<Statement, Terminator> = match name {
        "assign" => assign(Rvalue::Use(local(5))),
        "start" => Ok(Statement::StorageLive(LocalId(0))),
        "store_done" => Ok(store(done())),
        "store_computed" => Ok(store(local(5))),
        "delete_done" => assign(Rvalue::DictRemoveKey {
            dict: local(1),
            key: done(),
        }),
        "push" => assign(Rvalue::ListPush {
            list: local(1),
            item: local(5),
        }),
        "entry_update" => Ok(Statement::DictEntryUpdate {
            base: LocalId(1),
            index: done(),
            current: LocalId(0),
            default: Constant::Int(0),
            value: Rvalue::Use(local(0)),
        }),
        "set_date" => assign(Rvalue::DateSetTime {
            date: local(1),
            value: local(5),
        }),
        "yield" => assign(Rvalue::GeneratorYield {
            value: Some(local(5)),
        }),
        "call" => call(Callee::Indirect(local(5)), Vec::new()),
        "write_back" => call(
            Callee::Builtin(BuiltinFn::ErasedListWriteBack),
            vec![local(1)],
        ),
        "await" => Err(Terminator::Await {
            future: local(5),
            dest: LocalId(0),
            target: BlockId(1),
            unwind,
        }),
        "go_on" => Err(Terminator::Goto(BlockId(1))),
        _ => return Err(format!("{name} is not a step")),
    };
    let mut changes = Vec::new();
    let note = |change: Change<'_>| {
        changes.push(match change {
            Change::Variable(local) => json!(["sets", local.0]),
            Change::Property(Target::Local(local), PropertyKey::Computed) => {
                json!(["writes", local.0, null])
            }
            Change::Property(Target::Local(local), PropertyKey::Named(_)) => {
                json!(["writes", local.0, 3])
            }
            Change::Unnamed => json!(["unnamed"]),
            Change::Global(_) | Change::Property(..) => json!(format!("{change:?}")),
        });
    };
    match &found {
        Ok(statement) => statement.changes(note),
        Err(terminator) => terminator.changes(note),
    }
    Ok(changes)
}

#[test]
fn each_step_changes_what_the_cases_say() -> Result<(), String> {
    let cases: Value = serde_json::from_str(CASES).map_err(|error| error.to_string())?;
    let all = cases["cases"].as_array().ok_or("no cases")?;
    for case in all {
        let name = case["step"].as_str().ok_or("a case without a step")?;
        let changes = Value::from(step(name)?);
        if changes != case["changes"] {
            return Err(format!("{}: {name} changes {changes}", case["name"]));
        }
    }
    Ok(())
}
