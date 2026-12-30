//! Drops the records the compiler named that no value of the program is.
//!
//! An object type without a name (`{ unit: Unit }`) becomes a struct named by
//! its fields. The types of a program are lowered several times before each
//! alias they name is known, and a lowering that came too early leaves the
//! struct it made: its field has an unknown type, and nothing names it. The
//! struct of a type the program declares and never uses is the same. Neither is
//! in what a person would write.
//!
//! A record the program names stays: it is what the program declares.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, SymbolOrigin, Type, TypeId};

use crate::{Callee, Mir, Rvalue, Statement, Terminator};

/// Drop every record of `mir` that the compiler named and that nothing else names.
pub fn drop_unused_records(mir: &mut Mir) {
    let used = used_records(mir);
    let symbols = &mir.symbols;
    mir.interfaces.retain(|record| {
        symbols.origin(record.name) != SymbolOrigin::Synthesized || used.contains(&record.name)
    });
    // The lookups by name hold positions in the list.
    mir.clear_index();
}

/// The names of the records the emitter may spell: those a value of `mir` is or
/// may hold, a call names as a type argument, or a union has as an arm.
fn used_records(mir: &Mir) -> HashSet<Symbol> {
    let records: HashMap<Symbol, _> = mir
        .interfaces
        .iter()
        .filter(|record| mir.symbols.origin(record.name) == SymbolOrigin::Synthesized)
        .map(|record| (record.name, record))
        .collect();
    let mut types = Vec::new();
    let mut names = Vec::new();
    let mut hold = |ty| types.push(ty);
    for function in &mir.functions {
        function.visit_types(&mut hold);
    }
    for closure in &mir.closures {
        closure.visit_types(&mut hold);
    }
    for class in &mir.classes {
        class.visit_types(&mut hold);
        names.extend(&class.implements);
    }
    for global in &mir.globals {
        global.visit_types(&mut hold);
    }
    types.extend(&mir.inherited_member_types);
    for record in &mir.interfaces {
        if !records.contains_key(&record.name) {
            record.visit_types(&mut |ty| types.push(ty));
            names.extend(record.extends.iter().map(|heritage| heritage.parent));
        }
    }
    for block in mir.bodies().flat_map(|body| body.blocks) {
        let called = block.terminator.as_ref().and_then(called_value);
        let values = block.statements.iter().filter_map(Statement::value);
        for value in values.chain(called) {
            types.extend(value.type_args().iter().flat_map(|args| args.types()));
            if let Rvalue::Struct { class: name, .. }
            | Rvalue::BoundField { bound: name, .. }
            | Rvalue::BoundMethod { bound: name, .. } = value
            {
                names.push(*name);
            }
        }
        if let Some(Terminator::Call {
            callee: Callee::Static(_, args),
            ..
        }) = &block.terminator
        {
            types.extend(args.types());
        }
    }
    // The enum of a union is declared for every union of the type table: the
    // emitter derives some that no value has.
    types.extend(
        (0..)
            .map(TypeId)
            .zip(mir.types.all())
            .filter(|(_, kind)| matches!(kind, Type::Union(_)))
            .map(|(ty, _)| ty),
    );
    let mut used = HashSet::new();
    let mut seen: HashSet<TypeId> = HashSet::new();
    loop {
        while let Some(ty) = types.pop() {
            if !seen.insert(ty) {
                continue;
            }
            let Some(kind) = mir.types.get(ty) else {
                continue;
            };
            if let Type::Class { name, .. } = kind {
                names.push(*name);
            }
            types.extend(kind.children());
        }
        let Some(name) = names.pop() else {
            return used;
        };
        if used.insert(name)
            && let Some(record) = records.get(&name)
        {
            record.visit_types(&mut |ty| types.push(ty));
            names.extend(record.extends.iter().map(|heritage| heritage.parent));
        }
    }
}

/// The operation `terminator` calls.
const fn called_value(terminator: &Terminator) -> Option<&Rvalue> {
    if let Terminator::Call {
        callee: Callee::Op(value, _),
        ..
    } = terminator
    {
        return Some(value);
    }
    None
}

#[cfg(test)]
mod tests {
    use smelt_hir::{
        OriginalNameTable, Symbol, SymbolInterner, SynthesizedName, Type, TypeInterner, Visibility,
    };

    use super::drop_unused_records;
    use crate::{Mir, MirField, MirInterface};

    /// A record named `name` with one field for each of `fields`.
    fn record(name: Symbol, fields: &[Type], types: &mut TypeInterner) -> MirInterface {
        MirInterface {
            name,
            type_params: Vec::new(),
            extends: Vec::new(),
            fields: fields
                .iter()
                .map(|ty| MirField {
                    name,
                    ty: types.intern(ty.clone()),
                    visibility: Visibility::Public,
                    optional: false,
                    span: smelt_hir::Span::new(smelt_hir::FileId(0), 0, 0),
                })
                .collect(),
            methods: Vec::new(),
            decode_facts: Vec::new(),
        }
    }

    /// Nothing names the first record, so it goes with the one only it holds.
    /// A union and a record of the program name the two that stay, and each is
    /// still found by its name, though a pass asked for one before.
    #[test]
    fn a_record_nothing_names_goes_and_the_rest_are_found() {
        let mut symbols = SymbolInterner::default();
        let mut types = TypeInterner::default();
        let mut made = |name: &str| symbols.intern_synthesized(&SynthesizedName::new(name));
        let [stale, inner, held, arm] = ["Stale", "Inner", "Held", "Arm"].map(&mut made);
        let declared = symbols.intern("Declared");
        let class = |name| Type::Class {
            name,
            args: Vec::new(),
        };
        let arm_ty = types.intern(class(arm));
        let other = types.intern(Type::Float);
        types.intern(Type::Union(vec![arm_ty, other]));
        let interfaces = vec![
            record(stale, &[class(inner)], &mut types),
            record(inner, &[], &mut types),
            record(declared, &[class(held)], &mut types),
            record(held, &[], &mut types),
            record(arm, &[], &mut types),
        ];
        let mut mir = Mir::new(types, symbols, OriginalNameTable::default());
        mir.interfaces = interfaces;
        assert!(mir.has_interface(stale));
        drop_unused_records(&mut mir);
        for name in [stale, inner] {
            assert!(!mir.has_interface(name));
        }
        for name in [declared, held, arm] {
            let found = mir.interface_named(name).map(|record| record.name);
            assert_eq!(found, Some(name));
        }
    }
}
