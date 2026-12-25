//! The definitions of a program's variables, read off its bodies.

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Base64Op, CryptoOp, HashOp, HostModuleOp, Language, PathOp, PrimitiveCastOp,
    StringNormalizeForm, Type, TypeId,
};

use super::{Definitions, Made, Slot};
use crate::closure_sites::SiteLookup;
use crate::{
    BodyOwner, Callee, Constant, FuncId, HirOrigin, LocalId, Mir, MirBody, MirFunction,
    MirGlobalInit, Operand, Place, Rvalue, Statement, Terminator,
};

/// The encodings of a digest whose alphabet has no `%`. Node has others, `latin1`
/// among them, that write any character.
const PLAIN_ENCODINGS: [&str; 3] = ["hex", "base64", "base64url"];

/// Every definition of the variables of `mir`.
pub(super) fn of_mir(mir: &Mir) -> Definitions {
    let mut found = Definitions::default();
    let called: HashSet<FuncId> = mir
        .functions
        .iter()
        .filter(|function| calls_are_known(mir, function))
        .map(|function| function.id)
        .collect();
    for (index, global) in mir.globals.iter().enumerate() {
        if let Ok(slot) = u32::try_from(index) {
            let made = match &global.init {
                MirGlobalInit::Constant(constant) => of_constant(constant),
                MirGlobalInit::Call(function) => answer(mir, *function),
            };
            found.add(Slot::Global(slot), made);
        }
    }
    for body in mir.bodies() {
        define_parameters(mir, body, &called, &mut found);
        let reader = Reader::new(mir, body);
        for block in body.blocks {
            for statement in &block.statements {
                define_by_statement(&reader, statement, &mut found);
            }
            if let Some(terminator) = &block.terminator {
                define_by_terminator(&reader, terminator, &called, &mut found);
            }
        }
    }
    define_captures(mir, &mut found);
    found
}

/// Whether every call of `function` is a direct one in the program. A method can be
/// called through an interface or a subclass, and an exported function by another
/// module (`integer_range::parameters`).
fn calls_are_known(mir: &Mir, function: &MirFunction) -> bool {
    matches!(function.origin, HirOrigin::Body(_))
        && function.language == Language::TypeScript
        && !function.is_generator
        && !function.is_test
        && mir.private_functions.contains(&function.id)
}

/// What `function` returns. A generator returns the object that runs it.
fn answer(mir: &Mir, function: FuncId) -> Made {
    match mir.function(function) {
        Some(found) if !found.is_generator => Made::Of(vec![Slot::Answer(function)]),
        _ => Made::Anything,
    }
}

/// The parameters of `body` that a call not in the program may give a value.
fn define_parameters(
    mir: &Mir,
    body: MirBody<'_>,
    called: &HashSet<FuncId>,
    found: &mut Definitions,
) {
    let function = match body.owner {
        BodyOwner::Function(id) if called.contains(&id) => mir.function(id),
        BodyOwner::Function(_) | BodyOwner::Closure(_) => None,
    };
    for (position, param) in body.params.iter().enumerate() {
        if function.is_none_or(|known| known.rest == Some(position)) {
            found.add(Slot::Local(body.owner, *param), Made::Anything);
        }
    }
}

/// A closure and the body around it share a captured variable: what one writes, the
/// other reads.
fn define_captures(mir: &Mir, found: &mut Definitions) {
    for (closure, site) in mir.closures.iter().zip(mir.closure_sites()) {
        for (position, capture) in closure.captures.iter().enumerate() {
            let Some(inner) = capture.target_local else {
                continue;
            };
            let inside = Slot::Local(BodyOwner::Closure(closure.id), inner);
            let outside = match &site {
                SiteLookup::One(made) => made
                    .captures
                    .get(position)
                    .and_then(Operand::local)
                    .map(|local| Slot::Local(made.owner, local)),
                SiteLookup::Unconstructed | SiteLookup::Many => None,
            };
            let Some(outside) = outside else {
                found.add(inside, Made::Anything);
                continue;
            };
            found.add(inside, Made::Of(vec![outside]));
            found.add(outside, Made::Of(vec![inside]));
        }
    }
}

/// The definitions `statement` makes.
fn define_by_statement(reader: &Reader<'_>, statement: &Statement, found: &mut Definitions) {
    match statement {
        Statement::Assign { dest, value }
        | Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        } => found.add(reader.slot(*dest), reader.value(value)),
        Statement::DictEntryUpdate { current, .. } => {
            found.add(reader.slot(*current), Made::Anything);
        }
        Statement::AssignPlace { .. } | Statement::StorageLive(_) => {}
    }
    if let Some(value) = statement.value() {
        define_global(reader, value, found);
    }
}

/// The definition of a module's `let` that `value` makes.
fn define_global(reader: &Reader<'_>, value: &Rvalue, found: &mut Definitions) {
    if let Rvalue::GlobalSet {
        global,
        value: given,
    }
    | Rvalue::GlobalTextPush {
        global,
        piece: given,
    } = value
    {
        found.add(Slot::Global(*global), reader.operand(given));
    }
}

/// The definitions `terminator` makes: the results of calls, the arguments they pass,
/// and what the body returns.
fn define_by_terminator(
    reader: &Reader<'_>,
    terminator: &Terminator,
    called: &HashSet<FuncId>,
    found: &mut Definitions,
) {
    let handler = match terminator {
        Terminator::Call {
            callee,
            args,
            dest,
            unwind,
            ..
        } => {
            let made = match callee {
                Callee::Static(function, _) => {
                    if called.contains(function) {
                        pass_arguments(reader, *function, args, found);
                    }
                    answer(reader.mir, *function)
                }
                Callee::Op(value, _) => {
                    define_global(reader, value, found);
                    reader.value(value)
                }
                Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => Made::Anything,
            };
            found.add(reader.slot(*dest), made);
            unwind
        }
        Terminator::Await {
            future,
            dest,
            unwind,
            ..
        } => {
            found.add(reader.slot(*dest), reader.operand(future));
            unwind
        }
        Terminator::Return(value) => {
            if let BodyOwner::Function(function) = reader.body.owner {
                found.add(Slot::Answer(function), reader.operand(value));
            }
            return;
        }
        Terminator::Goto(_)
        | Terminator::Switch { .. }
        | Terminator::Match { .. }
        | Terminator::Throw(_) => return,
    };
    if let Some(thrown) = handler.and_then(|edge| edge.exception_local) {
        found.add(reader.slot(thrown), Made::Anything);
    }
}

/// A call of `function` with `args` gives its parameters their values. One the call
/// leaves out is `undefined`.
fn pass_arguments(
    reader: &Reader<'_>,
    function: FuncId,
    args: &[Operand],
    found: &mut Definitions,
) {
    let Some(callee) = reader.mir.function(function) else {
        return;
    };
    for (position, param) in callee.params.iter().enumerate() {
        let made = args
            .get(position)
            .map_or(Made::PLAIN, |arg| reader.operand(arg));
        found.add(Slot::Local(BodyOwner::Function(function), *param), made);
    }
}

/// Where the text of a constant comes from.
fn of_constant(constant: &Constant) -> Made {
    match constant {
        Constant::String(text) if !text.contains('%') => Made::PLAIN,
        Constant::StringUnits(units) if !units.contains(&u16::from(b'%')) => Made::PLAIN,
        Constant::Bool(_)
        | Constant::Int(_)
        | Constant::Float(_)
        | Constant::BigInt(_)
        | Constant::PyInt(_)
        | Constant::Undefined
        | Constant::None => Made::PLAIN,
        Constant::String(_) | Constant::StringUnits(_) | Constant::Symbol(_) => Made::Anything,
    }
}

/// Reads the values of one body.
pub(super) struct Reader<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// What each temporary that is assigned once and read once is assigned.
    temps: HashMap<LocalId, &'mir Rvalue>,
}

impl<'mir> Reader<'mir> {
    /// The reader of `body`.
    pub(super) fn new(mir: &'mir Mir, body: MirBody<'mir>) -> Self {
        let single = body.view().single_use_temps();
        let temps = body
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .filter_map(|statement| match statement {
                Statement::Assign { dest, value } if single.contains(dest) => Some((*dest, value)),
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            })
            .collect();
        Self { mir, body, temps }
    }

    /// The variable `local` of the body.
    const fn slot(&self, local: LocalId) -> Slot {
        Slot::Local(self.body.owner, local)
    }

    /// Whether every value of `ty` is a primitive written without a `%`: all are but
    /// strings and symbols.
    fn is_plain_type(&self, ty: TypeId) -> bool {
        let types = &self.mir.types;
        match types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::PyInt
                | Type::Float
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::None(_),
            ) => true,
            Some(Type::Optional(inner, _)) => self.is_plain_type(*inner),
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.is_plain_type(*arm)),
            _ => false,
        }
    }

    /// Where the text of `operand` comes from.
    pub(super) fn operand(&self, operand: &Operand) -> Made {
        let place = match operand {
            Operand::Const(constant) => return of_constant(constant),
            Operand::Copy(place) | Operand::Move(place) => place,
        };
        if crate::int_bools::place_ty(self.mir, self.body, place)
            .is_some_and(|ty| self.is_plain_type(ty))
        {
            return Made::PLAIN;
        }
        match place {
            Place::Local(local) => Made::Of(vec![self.slot(*local)]),
            Place::Index { base, .. } => self.element(*base),
            Place::Field { .. } | Place::Global { .. } => Made::Anything,
        }
    }

    /// Where the text of an element of `base` comes from: a character of a string is
    /// one of its own, and a typed array holds numbers.
    fn element(&self, base: LocalId) -> Made {
        let types = &self.mir.types;
        let held = self
            .body
            .local_decl(base)
            .and_then(|decl| types.get(decl.ty))
            .and_then(|ty| match ty {
                Type::Optional(inner, _) => types.get(*inner),
                other => Some(other),
            });
        match held {
            Some(ty) if ty.is_text() => Made::Of(vec![self.slot(base)]),
            Some(Type::Class { name, .. })
                if self
                    .mir
                    .symbols
                    .get(*name)
                    .is_some_and(smelt_stdlib::is_typed_array_class_name) =>
            {
                Made::PLAIN
            }
            _ => Made::Anything,
        }
    }

    /// Where the text of all of `operands` together comes from.
    fn all<'op>(&self, operands: impl IntoIterator<Item = &'op Operand>) -> Made {
        operands.into_iter().fold(Made::PLAIN, |made, operand| {
            made.with(self.operand(operand))
        })
    }

    /// Where the texts in the list `items` come from. A list that something else holds
    /// may be given others, so only a temporary the read uses up is followed.
    fn items(&self, items: &Operand) -> Made {
        let types = &self.mir.types;
        if let Some(Type::List(item)) =
            crate::int_bools::operand_ty(self.mir, self.body, items).and_then(|ty| types.get(ty))
            && self.is_plain_type(*item)
        {
            return Made::PLAIN;
        }
        match items.local().and_then(|local| self.temps.get(&local)) {
            Some(Rvalue::List(values)) => self.all(values),
            Some(Rvalue::StringSplit { haystack, .. } | Rvalue::StringChars { haystack, .. }) => {
                self.operand(haystack)
            }
            _ => Made::Anything,
        }
    }

    /// Where the text of `value` comes from.
    fn value(&self, value: &Rvalue) -> Made {
        if Self::writes_plain_text(value) {
            return Made::PLAIN;
        }
        // Every character is one of the operand's, or none of them is a `%`.
        if let Rvalue::Use(operand)
        | Rvalue::Await(operand)
        | Rvalue::PresentValue { value: operand, .. }
        | Rvalue::UnknownCast { value: operand, .. }
        | Rvalue::PrimitiveCast {
            op: PrimitiveCastOp::ToString | PrimitiveCastOp::ToPrimitive,
            operand,
        }
        | Rvalue::StringCase { operand, .. }
        | Rvalue::StringTrim { operand, .. }
        | Rvalue::StringRepeat { operand, .. }
        | Rvalue::StringCharAt { operand, .. }
        | Rvalue::StringSlice { operand, .. }
        | Rvalue::StringToWellFormed { operand }
        | Rvalue::StringRemoveAffix {
            haystack: operand, ..
        }
        // The compatibility forms turn a fullwidth percent sign into `%`.
        | Rvalue::StringNormalize {
            form: StringNormalizeForm::Nfc | StringNormalizeForm::Nfd,
            operand,
        } = value
        {
            return self.operand(operand);
        }
        if let Rvalue::Binary { lhs, rhs, .. }
        | Rvalue::StringPad {
            operand: lhs,
            pad: rhs,
            ..
        }
        | Rvalue::StringReplace {
            haystack: lhs,
            replacement: rhs,
            ..
        } = value
        {
            return self.all([lhs, rhs]);
        }
        if let Rvalue::StringJoin { items, separator } = value {
            return self.items(items).with(self.operand(separator));
        }
        if let Rvalue::GlobalGet { global } = value {
            return Made::Of(vec![Slot::Global(*global)]);
        }
        // `resolve` and `relative` read the working directory.
        if let Rvalue::HostModuleCall {
            op:
                HostModuleOp::Path(
                    PathOp::Join
                    | PathOp::Normalize
                    | PathOp::Dirname
                    | PathOp::Basename
                    | PathOp::Extname,
                ),
            args,
        } = value
        {
            return self.all(args);
        }
        Made::Anything
    }

    /// Whether `value` is a text whose alphabet has no `%`, whatever it is made from.
    fn writes_plain_text(value: &Rvalue) -> bool {
        match value {
            Rvalue::NumericToStringRadix { .. }
            | Rvalue::NumericFormat { .. }
            | Rvalue::TypeofValue { .. }
            | Rvalue::DateToIsoString { .. }
            | Rvalue::DateToUtcString { .. }
            | Rvalue::DateToString { .. }
            | Rvalue::CryptoOp {
                op: CryptoOp::RandomUuid,
                ..
            }
            | Rvalue::Base64Transcode {
                op: Base64Op::Encode,
                ..
            } => true,
            Rvalue::HostModuleCall {
                op: HostModuleOp::Hash(HashOp::DigestText),
                args,
            } => matches!(
                args.get(1),
                Some(Operand::Const(Constant::String(encoding)))
                    if PLAIN_ENCODINGS.contains(&encoding.as_str())
            ),
            _ => false,
        }
    }
}
