//! The Python classes whose instances `==` tells apart by identity.
//!
//! Python's `==`, `in`, `list.index`, `list.count` and `list.remove` ask the
//! objects' own `__eq__`, and a class that defines none answers with identity:
//! `P(1) == P(1)` is false. A by-value struct has no identity and compares its
//! fields, so such a class is a shared handle where the program compares its
//! instances (`crate::classify::reference_classes`), whose cell address is the
//! identity. A class nothing compares keeps its by-value struct.
//!
//! A class whose `==` runs a method (`MirClassProtocol::Eq`) is one too: `in`
//! finds an object that is the item before it asks. A dataclass compares its
//! fields, so it is not lifted, nor is a class with one above or below it: a
//! value of the base type may be an instance of the other. No two members of an
//! `Enum` without an `__eq__` are equal, so its by-value struct already tells them
//! apart.
//!
//! The classes are read off the type of what is compared, through the
//! containers and dataclasses whose own `==` asks their items'. A value whose
//! type does not say what it is (an `Any`, one of a type parameter) may be an
//! instance of any class.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-private helper, called from `classify`"
)]

use std::collections::HashSet;

use smelt_hir::{BinOp, ClassKind, Language, PyNumericOp, Symbol, Type, TypeId};
use smelt_mir::{BasicBlock, LocalDecl, Mir, MirClass, Rvalue};

use crate::classify::class_chain_declares_method;
use crate::function_identity::{block_operations, identity_operands};
use crate::generic_inspection::absent_only_locals;
use crate::record_identity::{bodies, operand_type};

/// The classes some Python body compares, and that compare by identity.
pub(crate) fn identity_equal_classes(mir: &Mir) -> HashSet<Symbol> {
    let mut compared = Compared::default();
    for (locals, blocks, language) in bodies(mir) {
        if language == Language::Python {
            compared.collect_body(mir, locals, blocks);
        }
    }
    // A key of no static type is compared with the others.
    compared.any |= crate::class_keys::has_dynamic_keys(mir);
    if !compared.any && compared.classes.is_empty() {
        return HashSet::new();
    }
    let by_value = classes_near_an_equality(mir);
    mir.classes
        .iter()
        .filter(|class| compared.any || compared.classes.contains(&class.name))
        .map(|class| class.name)
        .filter(|name| {
            crate::dataclass_equality::equality_method(mir, *name).is_some()
                || crate::dataclass_equality::asks_a_field(mir, *name)
                || !mir.class_named(*name).is_some_and(is_enum)
                    && !mir
                        .class_mro(*name)
                        .iter()
                        .any(|base| by_value.contains(base))
        })
        .collect()
}

/// What the Python bodies compare.
#[derive(Default)]
struct Compared {
    /// The classes.
    classes: HashSet<Symbol>,
    /// Whether some compared value may be an instance of any class.
    any: bool,
    /// The types already read.
    seen: HashSet<TypeId>,
}

impl Compared {
    /// Add what one body compares.
    fn collect_body(&mut self, mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) {
        let absent = absent_only_locals(locals, blocks);
        for operation in blocks.iter().flat_map(block_operations) {
            // An object with no `__hash__` of its own hashes by which one it is.
            self.any |= matches!(
                operation,
                Rvalue::PyNumericCall {
                    op: PyNumericOp::HashValue,
                    ..
                }
            );
            // `x in xs` of two types that share none looks for any object.
            self.any |= matches!(operation, Rvalue::PyValueContains { .. });
            if !asks_equality(operation) {
                continue;
            }
            let Some(operands) = identity_operands(operation) else {
                continue;
            };
            // `x == None` compares no two objects.
            if operands.iter().any(|operand| {
                operand
                    .local()
                    .is_some_and(|local| absent.contains_key(&local))
            }) {
                continue;
            }
            for ty in operands
                .into_iter()
                .filter_map(|operand| operand_type(mir, locals, operand))
            {
                self.collect_type(mir, ty);
            }
        }
    }

    /// Add the classes a comparison of values of type `ty` compares instances
    /// of.
    fn collect_type(&mut self, mir: &Mir, ty: TypeId) {
        if !self.seen.insert(ty) {
            return;
        }
        let Some(kind) = mir.types.get(ty) else {
            return;
        };
        if matches!(kind, Type::PyValue | Type::Unknown | Type::TypeParam { .. }) {
            self.any = true;
        }
        for child in kind.children() {
            self.collect_type(mir, child);
        }
        let Type::Class { name, .. } = kind else {
            return;
        };
        self.classes.insert(*name);
        let dataclass = mir.class_named(*name).filter(|class| is_dataclass(class));
        for field in dataclass.into_iter().flat_map(|class| &class.fields) {
            self.collect_type(mir, field.ty);
        }
    }
}

/// Whether `operation` asks `==` of two values. Python's `is` is an identity
/// test whatever the class (`crate::record_identity`).
fn asks_equality(operation: &Rvalue) -> bool {
    if let Rvalue::Binary { op, .. } = operation {
        return matches!(op, BinOp::Eq | BinOp::NotEq);
    }
    identity_operands(operation).is_some()
}

/// The classes with an equality of their own (a dataclass's, an `__eq__`, that
/// of a base outside the program), and those above or below one.
fn classes_near_an_equality(mir: &Mir) -> HashSet<Symbol> {
    let method = mir
        .classes
        .iter()
        .flat_map(|class| &class.methods)
        .filter_map(|id| mir.function(*id))
        .find_map(|function| {
            if let smelt_mir::HirOrigin::ClassMethod { method, .. } = function.origin {
                (mir.symbols.source(method) == Some("__eq__")).then_some(method)
            } else {
                None
            }
        });
    let mut near = HashSet::new();
    for class in &mir.classes {
        let chain = mir.class_mro(class.name);
        let outside = |name: &Symbol| {
            mir.class_named(*name)
                .is_none_or(|found| found.base.is_some_and(|base| !mir.has_class(base)))
        };
        let has_equality = chain
            .iter()
            .any(|name| mir.class_named(*name).is_some_and(is_dataclass))
            || chain.iter().any(outside)
            || method.is_some_and(|eq| class_chain_declares_method(mir, class.name, eq));
        if has_equality {
            near.extend(chain);
        }
    }
    near
}

/// Whether `class` is a Python `Enum`.
pub(crate) fn is_enum(class: &MirClass) -> bool {
    class
        .protocols
        .iter()
        .any(|protocol| matches!(protocol, smelt_mir::MirClassProtocol::PyEnum { .. }))
}

/// Whether `class` compares its fields: a dataclass without `eq=False`.
const fn is_dataclass(class: &MirClass) -> bool {
    matches!(
        class.kind,
        ClassKind::DataclassLike {
            compared: Some(_),
            ..
        }
    )
}
