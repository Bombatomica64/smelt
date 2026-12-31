//! Python classes whose instances are written as `object` writes them.
//!
//! An instance of a class with no `__repr__` has the text
//! `<__main__.Engine object at 0x7f3c5a1b2d90>`: its class and its identity.
//! The classes a program writes that way are those its printed values hold, and
//! those below them, which a slot of theirs may hold. The address is the shared
//! cell's, so they are reference classes (`crate::classify`).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the classification and the text emitters read the same set"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    AbsentSpelling, BuiltinFn, Callee, LocalDecl, Mir, MirClass, MirClassProtocol, Operand, Rvalue,
    Terminator,
};

use crate::place_types::operand_ty;

/// The classes of `mir` whose instances a Python body writes with `object`'s
/// text.
pub(crate) fn object_text_classes(mir: &Mir) -> HashSet<Symbol> {
    let mut written = Written::default();
    let bodies = mir
        .functions
        .iter()
        .map(|function| (&function.locals, &function.blocks))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (&closure.locals, &closure.blocks)),
        );
    for (locals, blocks) in bodies {
        for block in blocks {
            for value in block
                .statements
                .iter()
                .filter_map(smelt_mir::Statement::value)
            {
                written.value(mir, locals, value);
            }
            if let Some(terminator) = &block.terminator {
                written.terminator(mir, locals, terminator);
            }
        }
    }
    let below_a_written = |class: &MirClass| {
        mir.class_mro(class.name)
            .iter()
            .any(|above| written.classes.contains(above))
    };
    mir.classes
        .iter()
        .filter(|class| object_text_name(class).is_some())
        .filter(|class| written.any_class || below_a_written(class))
        .map(|class| class.name)
        .collect()
}

/// The name `object` writes for an instance of `class` (`app.Engine`); `None`
/// for a class with a text of its own, defined or inherited.
pub(crate) fn object_text_name(class: &MirClass) -> Option<Symbol> {
    class.protocols.iter().find_map(|protocol| match protocol {
        MirClassProtocol::ObjectRepr { name } => Some(*name),
        MirClassProtocol::Str { .. }
        | MirClassProtocol::Repr { .. }
        | MirClassProtocol::Eq { .. }
        | MirClassProtocol::Hash { .. }
        | MirClassProtocol::PyEnum { .. }
        | MirClassProtocol::PyNamedTuple
        | MirClassProtocol::PyTypedDict { .. }
        | MirClassProtocol::PyException { .. } => None,
    })
}

/// The classes the values a program writes may hold.
#[derive(Default)]
struct Written {
    /// The classes.
    classes: HashSet<Symbol>,
    /// Whether one of them has no static type, or that of a type parameter, so
    /// that an instance of any class may be written.
    any_class: bool,
    /// The types already looked into.
    seen: HashSet<TypeId>,
}

impl Written {
    /// The value `value` writes, if it does.
    fn value(&mut self, mir: &Mir, locals: &[LocalDecl], value: &Rvalue) {
        if let Rvalue::PyStr { value: written }
        | Rvalue::PyRepr { value: written }
        | Rvalue::PythonDictRead { key: written, .. }
        | Rvalue::DictPop { key: written, .. } = value
        {
            self.operand(mir, locals, written);
        }
        if let Rvalue::PyExceptionNew { args, .. } | Rvalue::PyExceptionArgsNew { args, .. } = value
        {
            for arg in args {
                self.operand(mir, locals, arg);
            }
        }
    }

    /// What `terminator` writes: the arguments of a `print`, or what a raising
    /// operation does.
    fn terminator(&mut self, mir: &Mir, locals: &[LocalDecl], terminator: &Terminator) {
        let Terminator::Call { callee, args, .. } = terminator else {
            return;
        };
        if let Callee::Builtin(BuiltinFn::ConsoleLog {
            absent: AbsentSpelling::None,
            ..
        }) = callee
        {
            for arg in args {
                self.operand(mir, locals, arg);
            }
        }
        if let Callee::Op(value, _) = callee {
            self.value(mir, locals, value);
        }
    }

    /// The operand `operand` is written.
    fn operand(&mut self, mir: &Mir, locals: &[LocalDecl], operand: &Operand) {
        if let Some(ty) = operand_ty(mir, locals, operand) {
            self.type_id(mir, ty);
        }
    }

    /// A value of type `ty` is written, with the items it holds.
    fn type_id(&mut self, mir: &Mir, ty: TypeId) {
        let Some(found) = mir.types.get(ty) else {
            return;
        };
        if !self.seen.insert(ty) || matches!(found, Type::Function(_)) {
            return;
        }
        if let Type::Class { name, .. } = found {
            self.classes.insert(*name);
        }
        self.any_class |= matches!(found, Type::PyValue | Type::TypeParam { .. });
        for item in found.children() {
            self.type_id(mir, item);
        }
    }
}
