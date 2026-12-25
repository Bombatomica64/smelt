//! Reads of the fields stored as options.
//!
//! `this.q` is `undefined` until something sets it, and JavaScript hands that on:
//! only a member access, a call or an iteration of it throws. So:
//!
//! - a reader that has a place for `undefined` gets the option as it is: a
//!   comparison, a test, `typeof`, `??`, `?.`, the console, text, a slot of an
//!   optional or erased type;
//! - a local declared at the field's own type that is given such a read is an
//!   option too, and so is one it is copied to, or a closure captures it as;
//! - every other reader takes the value out ([`Rvalue::PresentValue`]). A member
//!   access throws JavaScript's `TypeError`. A slot whose type has no `undefined`
//!   (a parameter, a return value, an element, a plain field) cannot hold what
//!   Node would put there, so the read throws and says why.
//!
//! A temporary only read where the value is needed is taken out where it is read,
//! which is where JavaScript throws for `this.q.f(g())`: before `g` runs.
//!
//! Python raises where the attribute is read, so there nothing is handed on.

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Absence, BinOp, Language, PrimitiveCastOp, Span, Symbol, Type, TypeId, TypeInterner, UnaryOp,
};

use crate::type_arguments::substitute_and_intern;
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, FuncId, GlobalProjection, HirOrigin,
    LocalDecl, LocalId, LocalKind, Mir, MirClosureCapture, Operand, Place, Read, ReadMut, Rvalue,
    Statement, Terminator,
};

use super::super::super::LoweringFacts;
use super::super::super::scope::HandlerMarks;
use super::super::checked_reads::{Check, insert_checks, push_temp};

/// Gives every read of the `chosen` fields the behaviour the module docs state.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(super) fn check_reads(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
    chosen: &HashSet<(Symbol, Symbol)>,
) -> Result<(), String> {
    let program = Program::of(mir, chosen);
    let mut functions = std::mem::take(&mut mir.functions);
    let mut closures = std::mem::take(&mut mir.closures);
    let mut types = std::mem::take(&mut mir.types);
    let captures: Vec<Vec<MirClosureCapture>> = closures
        .iter()
        .map(|closure| closure.captures.clone())
        .collect();
    let mut languages: HashMap<BodyOwner, Language> = functions
        .iter()
        .map(|function| (BodyOwner::Function(function.id), function.language))
        .collect();
    let mut bodies: Vec<OpenBody<'_>> = Vec::new();
    for function in &mut functions {
        bodies.push(OpenBody {
            owner: BodyOwner::Function(function.id),
            params: &function.params,
            return_ty: function.return_ty,
            locals: &mut function.locals,
            blocks: &mut function.blocks,
        });
    }
    for closure in &mut closures {
        bodies.push(OpenBody {
            owner: BodyOwner::Closure(closure.id),
            params: &closure.params,
            return_ty: closure.return_ty,
            locals: &mut closure.locals,
            blocks: &mut closure.blocks,
        });
    }
    // A closure is written in the language of the body that builds it, and is
    // numbered after the one it is nested in.
    for body in &bodies {
        let language = languages
            .get(&body.owner)
            .copied()
            .unwrap_or(Language::TypeScript);
        for value in body.values() {
            if let Rvalue::Closure { id, .. } = value {
                languages.insert(BodyOwner::Closure(*id), language);
            }
        }
    }
    let unset = unset_locals(&program, &mut types, &bodies, &captures, &languages);
    let mut result = Ok(());
    for mut body in bodies {
        let mut reads = BodyReads {
            program: &program,
            types: &mut types,
            unset: unset.get(&body.owner).cloned().unwrap_or_default(),
            taken_out: HashMap::new(),
            hands_on: languages.get(&body.owner) != Some(&Language::Python),
            return_ty: body.return_ty,
        };
        for (local, present) in &reads.unset {
            if let Some(decl) = body.locals.get_mut(local.index()) {
                decl.ty = reads
                    .types
                    .intern(Type::Optional(*present, Absence::Undefined));
            }
        }
        let marks = facts.handler_marks.entry(body.owner).or_default();
        if let Err(error) = reads.check_body(&mut body, marks) {
            result = Err(format!("{:?}: {error}", body.owner));
        }
    }
    for closure in &mut closures {
        for capture in &mut closure.captures {
            let kept = capture
                .target_local
                .and_then(|local| closure.locals.get(local.index()));
            if let Some(decl) = kept
                && unset
                    .get(&BodyOwner::Closure(closure.id))
                    .is_some_and(|locals| {
                        capture
                            .target_local
                            .is_some_and(|local| locals.contains_key(&local))
                    })
            {
                capture.ty = decl.ty;
            }
        }
    }
    mir.functions = functions;
    mir.closures = closures;
    mir.types = types;
    result
}

/// One body while its reads are rewritten.
struct OpenBody<'a> {
    /// Whose it is.
    owner: BodyOwner,
    /// Its parameters.
    params: &'a [LocalId],
    /// What it returns.
    return_ty: TypeId,
    /// Its locals.
    locals: &'a mut Vec<LocalDecl>,
    /// Its blocks.
    blocks: &'a mut Vec<BasicBlock>,
}

impl OpenBody<'_> {
    /// Every statement.
    fn statements(&self) -> impl Iterator<Item = &Statement> {
        self.blocks.iter().flat_map(|block| &block.statements)
    }

    /// Every value a statement computes.
    fn values(&self) -> impl Iterator<Item = &Rvalue> {
        self.statements().filter_map(Statement::value)
    }

    /// The type of `local`.
    fn ty(&self, local: LocalId) -> Option<TypeId> {
        self.locals.get(local.index()).map(|decl| decl.ty)
    }
}

/// What the program declares, as the reads need to see it.
struct Program {
    /// Each class and interface.
    records: HashMap<Symbol, Shape>,
    /// The parameter types of each function.
    params: HashMap<FuncId, Vec<TypeId>>,
    /// The method each function is.
    methods: HashMap<FuncId, Symbol>,
    /// The type of each module-level global.
    globals: Vec<TypeId>,
    /// The source spelling of every symbol the messages can name.
    names: HashMap<Symbol, String>,
}

/// A base class and the arguments it is extended at.
type BaseClass = (Symbol, Vec<TypeId>);

/// The type a field is stored at, and whether that is a chosen option.
type StoredField = (TypeId, bool);

/// One class or interface.
struct Shape {
    /// Its type parameters.
    params: Vec<Symbol>,
    /// Its base classes, with the arguments it extends the first at.
    bases: Vec<BaseClass>,
    /// Its own fields: the stored type, and whether that is a chosen option.
    fields: HashMap<Symbol, StoredField>,
}

impl Program {
    /// Reads `mir`, whose `chosen` fields are already options.
    fn of(mir: &Mir, chosen: &HashSet<(Symbol, Symbol)>) -> Self {
        let fields = |record: Symbol, declared: &[crate::MirField]| {
            let known = |field: &crate::MirField| {
                let unset = chosen.contains(&(record, field.name));
                (field.name, (field.ty, unset))
            };
            declared.iter().map(known).collect()
        };
        let params = |declared: &[smelt_hir::TypeParamDef]| {
            declared.iter().map(|param| param.name).collect()
        };
        let mut records = HashMap::new();
        for interface in &mir.interfaces {
            let shape = Shape {
                params: params(&interface.type_params),
                bases: Vec::new(),
                fields: fields(interface.name, &interface.fields),
            };
            records.insert(interface.name, shape);
        }
        for class in &mir.classes {
            let first = class.base.map(|base| (base, class.base_args.clone()));
            let others = class.extra_bases.iter().map(|base| (*base, Vec::new()));
            let shape = Shape {
                params: params(&class.type_params),
                bases: first.into_iter().chain(others).collect(),
                fields: fields(class.name, &class.fields),
            };
            records.insert(class.name, shape);
        }
        let mut named = Vec::new();
        for shape in records.values() {
            named.extend(shape.fields.keys().copied());
        }
        let mut methods = HashMap::new();
        let mut taken = HashMap::new();
        for function in &mir.functions {
            if let HirOrigin::ClassMethod { method, .. } = function.origin {
                methods.insert(function.id, method);
                named.push(method);
            }
            let types = function.params.iter().filter_map(|param| {
                let decl = function.locals.get(param.index());
                decl.map(|found| found.ty)
            });
            taken.insert(function.id, types.collect());
        }
        for decl in mir.bodies().flat_map(|body| body.locals) {
            if let LocalKind::UserBinding(name) = decl.kind {
                named.push(name);
            }
        }
        let spelled = |name: Symbol| {
            let source = mir.names.get(name).or_else(|| mir.symbols.get(name));
            source.map(|text| (name, text.to_owned()))
        };
        Self {
            records,
            params: taken,
            methods,
            globals: mir.globals.iter().map(|global| global.ty).collect(),
            names: named.into_iter().filter_map(spelled).collect(),
        }
    }

    /// The source spelling of `name`.
    fn name(&self, name: Symbol) -> &str {
        self.names.get(&name).map_or("value", String::as_str)
    }

    /// The type the property `field` of a value of type `receiver` is stored at,
    /// and whether it is a chosen option.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "no other type has fields stored in a record"
    )]
    fn field(
        &self,
        types: &mut TypeInterner,
        receiver: TypeId,
        field: Symbol,
    ) -> Option<StoredField> {
        match types.get(receiver).cloned()? {
            Type::Optional(inner, _) | Type::Mapped(inner) => self.field(types, inner, field),
            Type::Dict(_, item) => Some((item, false)),
            Type::Union(arms) => {
                let found: Vec<_> = arms
                    .into_iter()
                    .filter_map(|arm| self.field(types, arm, field))
                    .collect();
                let unset = found.iter().find(|(_, unset)| *unset);
                unset.or_else(|| found.first()).copied()
            }
            Type::Class { name, args } => self.record_field(types, name, &args, field),
            _ => None,
        }
    }

    /// The field the constant `key` of an object literal of type `ty` names.
    fn property(&self, types: &TypeInterner, ty: TypeId, key: &Operand) -> Option<Symbol> {
        let Operand::Const(Constant::String(text)) = key else {
            return None;
        };
        let Some(Type::Class { name, .. }) = types.get(ty) else {
            return None;
        };
        let mut open = vec![*name];
        while let Some(shape) = open.pop().and_then(|record| self.records.get(&record)) {
            let mut own = shape.fields.keys();
            if let Some(field) = own.find(|field| self.name(**field) == text) {
                return Some(*field);
            }
            open.extend(shape.bases.iter().map(|(base, _)| *base));
        }
        None
    }

    /// [`Self::field`] of the record `name` at the type arguments `args`.
    fn record_field(
        &self,
        types: &mut TypeInterner,
        name: Symbol,
        args: &[TypeId],
        field: Symbol,
    ) -> Option<StoredField> {
        let shape = self.records.get(&name)?;
        let given: HashMap<Symbol, TypeId> = shape
            .params
            .iter()
            .copied()
            .zip(args.iter().copied())
            .collect();
        if let Some((ty, unset)) = shape.fields.get(&field) {
            return Some((substitute_and_intern(types, *ty, &given), *unset));
        }
        shape.bases.iter().find_map(|(base, base_args)| {
            let at: Vec<TypeId> = base_args
                .iter()
                .map(|arg| substitute_and_intern(types, *arg, &given))
                .collect();
            self.record_field(types, *base, &at, field)
        })
    }

    /// The type of the value `value` reads when it is one of the chosen fields and
    /// unset, by the types of the `locals` of its body.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "no other value is a plain read of a field"
    )]
    fn unset_read(
        &self,
        types: &mut TypeInterner,
        locals: &[LocalDecl],
        value: &Rvalue,
    ) -> Option<TypeId> {
        match value {
            Rvalue::Use(operand) => self.unset_field(types, locals, operand),
            Rvalue::BoundField { bound, field, .. } => {
                let found = self.record_field(types, *bound, &[], *field)?;
                present(types, found)
            }
            _ => None,
        }
    }

    /// The type of the present value of `operand` when it reads a chosen field.
    fn unset_field(
        &self,
        types: &mut TypeInterner,
        locals: &[LocalDecl],
        operand: &Operand,
    ) -> Option<TypeId> {
        let Some(Place::Field { base, field }) = operand.place() else {
            return None;
        };
        let receiver = locals.get(base.index())?.ty;
        let found = self.field(types, receiver, *field)?;
        present(types, found)
    }
}

/// The type inside the option a chosen field is stored as; `None` for a field that
/// is not chosen.
fn present(types: &TypeInterner, (stored, unset): StoredField) -> Option<TypeId> {
    match types.get(stored) {
        Some(Type::Optional(inner, _)) if unset => Some(*inner),
        _ => None,
    }
}

/// A local of one of the program's bodies.
type BodyLocal = (BodyOwner, LocalId);

/// The locals of each body that may hold an unset field, with the type of the
/// value they hold otherwise.
type UnsetLocals = HashMap<BodyOwner, HashMap<LocalId, TypeId>>;

/// Finds the locals declared at a chosen field's own type that are given a read of
/// it, directly or by a copy or a capture of such a local.
///
/// Such a local becomes an option, so it is one only where nothing but an
/// assignment writes it: a parameter, the answer of a call and a caught error keep
/// their type, and the read is checked there. The two sides of a capture have one
/// type, so what holds for one holds for the other.
fn unset_locals(
    program: &Program,
    types: &mut TypeInterner,
    bodies: &[OpenBody<'_>],
    captures: &[Vec<MirClosureCapture>],
    languages: &HashMap<BodyOwner, Language>,
) -> UnsetLocals {
    let mut kept: HashSet<BodyLocal> = HashSet::new();
    let mut found: HashMap<BodyLocal, TypeId> = HashMap::new();
    let mut links: Vec<[BodyLocal; 2]> = Vec::new();
    let mut copies: Vec<[BodyLocal; 2]> = Vec::new();
    let mut declared: HashMap<BodyLocal, TypeId> = HashMap::new();
    for body in bodies {
        let at = |local: LocalId| (body.owner, local);
        kept.extend(body.params.iter().copied().map(at));
        for terminator in body.blocks.iter().filter_map(|b| b.terminator.as_ref()) {
            kept.extend(
                terminator
                    .edges()
                    .iter()
                    .filter_map(|edge| edge.defines)
                    .map(at),
            );
        }
        let hands_on = languages.get(&body.owner) != Some(&Language::Python);
        for (index, decl) in body.locals.iter().enumerate() {
            if let Ok(id) = u32::try_from(index) {
                declared.insert(at(LocalId(id)), decl.ty);
                if !hands_on {
                    kept.insert(at(LocalId(id)));
                }
            }
        }
        for statement in body.statements() {
            let (Statement::Assign { dest, value }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                value,
            }) = statement
            else {
                continue;
            };
            if let Rvalue::Closure {
                id,
                captures: given,
            } = value
            {
                let targets = captures.get(id.index()).into_iter().flatten();
                for (operand, capture) in given.iter().zip(targets) {
                    if let (Some(source), Some(target)) = (operand.local(), capture.target_local) {
                        links.push([at(source), (BodyOwner::Closure(*id), target)]);
                    }
                }
            }
            if let Rvalue::Use(operand) = value
                && let Some(source) = operand.local()
            {
                copies.push([at(source), at(*dest)]);
            }
            if let Some(ty) = program.unset_read(types, body.locals, value)
                && body.ty(*dest) == Some(ty)
            {
                found.insert(at(*dest), ty);
            }
        }
    }
    loop {
        let before = kept.len();
        for [one, other] in &links {
            if kept.contains(one) || kept.contains(other) {
                kept.extend([*one, *other]);
            }
        }
        if kept.len() == before {
            break;
        }
    }
    found.retain(|local, _| !kept.contains(local));
    loop {
        let before = found.len();
        let turned = links.iter().map(|[one, other]| [*other, *one]);
        for [source, target] in copies.iter().chain(&links).copied().chain(turned) {
            if let Some(ty) = found.get(&source).copied()
                && !kept.contains(&target)
                && declared.get(&target) == Some(&ty)
            {
                found.insert(target, ty);
            }
        }
        if found.len() == before {
            break;
        }
    }
    let mut unset = UnsetLocals::new();
    for ((owner, local), ty) in found {
        unset.entry(owner).or_default().insert(local, ty);
    }
    unset
}

/// The checks of one body.
struct BodyReads<'a> {
    /// The program's declarations.
    program: &'a Program,
    /// The program's types.
    types: &'a mut TypeInterner,
    /// The locals that are options now, with the type of the value inside.
    unset: HashMap<LocalId, TypeId>,
    /// The temporaries that take the value out where they are written, each with
    /// the message of its first use.
    taken_out: HashMap<LocalId, String>,
    /// Whether an unset read can be handed on (JavaScript) or throws where it is
    /// (Python).
    hands_on: bool,
    /// What the body returns.
    return_ty: TypeId,
}

/// What one operand of a statement or terminator needs of its value.
struct Need {
    /// Whether the operand's place holds `undefined`.
    accepts: bool,
    /// What the throw says otherwise.
    message: String,
}

/// The uses of the locals of one body.
#[derive(Default)]
struct Uses {
    /// What the first use that needs the value of a local says without one.
    first: HashMap<LocalId, String>,
    /// The locals with a use that takes `undefined`.
    open: HashSet<LocalId>,
}

impl Uses {
    /// Adds a use of `local` that needs its value.
    fn need(&mut self, local: LocalId, message: &str) {
        self.first
            .entry(local)
            .or_insert_with(|| message.to_owned());
    }

    /// Adds the uses in reading `operand`.
    fn add(&mut self, reads: &BodyReads<'_>, operand: &Operand, need: &Need) {
        match operand.place() {
            Some(Place::Local(local)) if need.accepts => {
                self.open.insert(*local);
            }
            Some(Place::Local(local)) => self.need(*local, &need.message),
            Some(Place::Field { base, field }) => self.need(*base, &reads.reading(*field)),
            Some(Place::Index { base, index, .. }) => {
                self.need(*base, &reads.read_early(None));
                let message = reads.read_early(None);
                let whole = Need {
                    accepts: false,
                    message,
                };
                self.add(reads, index, &whole);
            }
            Some(Place::Global { .. }) | None => {}
        }
    }
}

impl BodyReads<'_> {
    /// Checks every read of the body. Positions are gone through from the end of
    /// each block, so what is added never moves one still to come.
    fn check_body(
        &mut self,
        body: &mut OpenBody<'_>,
        marks: &mut HandlerMarks,
    ) -> Result<(), String> {
        self.take_out_early(body);
        self.hold_bound_reads(body, marks)?;
        for index in 0..body.blocks.len() {
            let block =
                BlockId(u32::try_from(index).map_err(|error| format!("too many blocks: {error}"))?);
            let count = body.blocks.get(index).map_or(0, |b| b.statements.len());
            for position in (0..=count).rev() {
                let checks = self.checks_at(body, index, position)?;
                if checks.is_empty() {
                    continue;
                }
                if let Some(handler) = marks.at(block, position) {
                    let first = body.blocks.len();
                    let tail = insert_checks(body.blocks, block, position, checks, Some(handler))?;
                    marks.split(block, position, first, tail);
                } else if let Some(found) = body.blocks.get_mut(index) {
                    for check in checks.into_iter().rev() {
                        let statement = Statement::Assign {
                            dest: check.dest,
                            value: check.op,
                        };
                        found.statements.insert(position, statement);
                        marks.inserted(block, position);
                    }
                }
            }
        }
        Ok(())
    }

    /// Finds the temporaries every use of which needs the value: they hold it
    /// itself, taken out where they are written.
    fn take_out_early(&mut self, body: &mut OpenBody<'_>) {
        let mut uses = Uses::default();
        for block in body.blocks.iter() {
            for statement in &block.statements {
                let mut needs = self.statement_needs(body.locals, statement).into_iter();
                let stored = self.storing(statement);
                statement.reads(|read| match read {
                    Read::Base(base) => uses.need(base, &stored),
                    Read::Operand(operand) => {
                        if let Some(need) = needs.next() {
                            uses.add(self, operand, &need);
                        }
                    }
                });
            }
            if let Some(terminator) = &block.terminator {
                let mut needs = self.terminator_needs(body.locals, terminator).into_iter();
                terminator.reads(|operand| {
                    if let Some(need) = needs.next() {
                        uses.add(self, operand, &need);
                    }
                });
            }
        }
        let mut written: HashMap<LocalId, usize> = HashMap::new();
        for local in body.statements().filter_map(Statement::defs) {
            let count = written.entry(local).or_default();
            *count = count.saturating_add(1);
        }
        for (local, message) in uses.first {
            if uses.open.contains(&local) || written.get(&local) != Some(&1) {
                continue;
            }
            let decl = body.locals.get_mut(local.index());
            let Some(temp) = decl.filter(|found| found.kind == LocalKind::Temp) else {
                continue;
            };
            if let Some(ty) = self.unset.remove(&local) {
                temp.ty = ty;
                self.taken_out.insert(local, message);
            }
        }
    }

    /// Gives a read through a type parameter's bound a temporary of its own where
    /// its destination is no option, so the check has an operand to look at.
    fn hold_bound_reads(
        &mut self,
        body: &mut OpenBody<'_>,
        marks: &mut HandlerMarks,
    ) -> Result<(), String> {
        for index in 0..body.blocks.len() {
            let block =
                BlockId(u32::try_from(index).map_err(|error| format!("too many blocks: {error}"))?);
            let count = body.blocks.get(index).map_or(0, |b| b.statements.len());
            for position in (0..count).rev() {
                let Some(found) = body.blocks.get_mut(index) else {
                    continue;
                };
                let span = found.span;
                let Some(Statement::Assign { dest, value }) = found.statements.get_mut(position)
                else {
                    continue;
                };
                let into = body.locals.get(dest.index()).map(|decl| decl.ty);
                if !matches!(value, Rvalue::BoundField { .. })
                    || into.is_some_and(|ty| self.holds_undefined(ty))
                {
                    continue;
                }
                let Some(ty) = self.program.unset_read(self.types, body.locals, value) else {
                    continue;
                };
                let held = self.option_temp(body.locals, ty, span)?;
                let target = std::mem::replace(dest, held);
                let copy = Statement::Assign {
                    dest: target,
                    value: Rvalue::Use(Operand::Move(Place::Local(held))),
                };
                found.statements.insert(position.saturating_add(1), copy);
                marks.inserted(block, position.saturating_add(1));
            }
        }
        Ok(())
    }

    /// Adds a temporary that may hold an unset field of type `ty`.
    fn option_temp(
        &mut self,
        locals: &mut Vec<LocalDecl>,
        ty: TypeId,
        span: Span,
    ) -> Result<LocalId, String> {
        let option = self.types.intern(Type::Optional(ty, Absence::Undefined));
        let local = push_temp(locals, option, span)?;
        self.unset.insert(local, ty);
        Ok(local)
    }

    /// Rewrites the reads at `position` of block `index` that need a value, and
    /// answers the checks that take it out, in order.
    fn checks_at(
        &mut self,
        body: &mut OpenBody<'_>,
        index: usize,
        position: usize,
    ) -> Result<Vec<Check>, String> {
        let Some(found) = body.blocks.get_mut(index) else {
            return Ok(Vec::new());
        };
        let span = found.span;
        let mut failed = None;
        let mut taken = TakenOut {
            locals: body.locals,
            span,
            checks: Vec::new(),
        };
        if let Some(statement) = found.statements.get_mut(position) {
            let mut needs = self.statement_needs(taken.locals, statement).into_iter();
            let stored = self.storing(statement);
            statement.reads_mut(|read| {
                let done = match read {
                    ReadMut::Base(base) => self.settle_base(&mut taken, base, &stored),
                    ReadMut::Operand(operand) => needs
                        .next()
                        .map_or(Ok(()), |need| self.settle(&mut taken, operand, &need)),
                };
                if let Err(error) = done {
                    failed = Some(error);
                }
            });
        } else if let Some(terminator) = &mut found.terminator {
            let mut needs = self.terminator_needs(taken.locals, terminator).into_iter();
            terminator.reads_mut(|operand| {
                if let Some(need) = needs.next()
                    && let Err(error) = self.settle(&mut taken, operand, &need)
                {
                    failed = Some(error);
                }
            });
        }
        failed.map_or(Ok(taken.checks), Err)
    }

    /// Takes the value out of the option local `base` a place starts at.
    fn settle_base(
        &self,
        taken: &mut TakenOut<'_>,
        base: &mut LocalId,
        message: &str,
    ) -> Result<(), String> {
        let Some(ty) = self.unset.get(base).copied() else {
            return Ok(());
        };
        let held = Operand::Copy(Place::Local(*base));
        *base = taken.take_out(held, ty, message)?;
        Ok(())
    }

    /// Takes the values out that reading `operand` needs.
    fn settle(
        &mut self,
        taken: &mut TakenOut<'_>,
        operand: &mut Operand,
        need: &Need,
    ) -> Result<(), String> {
        let early = self.read_early(None);
        if let Operand::Copy(place) | Operand::Move(place) = operand {
            match place {
                Place::Field { base, field } => {
                    let message = self.reading(*field);
                    self.settle_base(taken, base, &message)?;
                }
                Place::Index { base, index, .. } => {
                    self.settle_base(taken, base, &early)?;
                    let whole = Need {
                        accepts: false,
                        message: early,
                    };
                    self.settle(taken, index, &whole)?;
                }
                Place::Local(_) | Place::Global { .. } => {}
            }
        }
        if need.accepts {
            return Ok(());
        }
        let unset = match operand.local() {
            Some(local) => self.unset.get(&local).copied(),
            None => self.program.unset_field(self.types, taken.locals, operand),
        };
        if let Some(ty) = unset {
            let read = operand.clone();
            let value = taken.take_out(read, ty, &need.message)?;
            *operand = Operand::Move(Place::Local(value));
        }
        Ok(())
    }

    /// What each operand of `statement` needs, in the order [`Statement::reads`]
    /// gives them.
    fn statement_needs(&mut self, locals: &[LocalDecl], statement: &Statement) -> Vec<Need> {
        let (slot, index) = match statement {
            Statement::Assign { dest, .. } => (locals.get(dest.index()).map(|decl| decl.ty), None),
            Statement::AssignPlace { place, .. } => {
                let index = match place {
                    Place::Index { index, .. }
                    | Place::Global {
                        projection: GlobalProjection::Index { index, .. },
                        ..
                    } => Some(index.as_ref()),
                    Place::Local(_) | Place::Field { .. } | Place::Global { .. } => None,
                };
                (self.place_ty(locals, place), index)
            }
            Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => (None, None),
        };
        let mut needs = Vec::new();
        statement.reads(|read| {
            let Read::Operand(operand) = read else {
                return;
            };
            let value = statement
                .value()
                .filter(|_| !index.is_some_and(|found| std::ptr::eq(found, operand)));
            let mut need = match value {
                Some(found) => self.value_need(locals, found, operand, slot),
                None => Need {
                    accepts: false,
                    message: self.unset_message(operand, locals),
                },
            };
            if let Statement::Assign { dest, .. } = statement
                && let Some(message) = self.taken_out.get(dest)
            {
                need.message.clone_from(message);
            }
            needs.push(need);
        });
        needs
    }

    /// What each operand of `terminator` needs, in the order
    /// [`Terminator::reads`] gives them.
    fn terminator_needs(&mut self, locals: &[LocalDecl], terminator: &Terminator) -> Vec<Need> {
        let mut needs = Vec::new();
        terminator.reads(|operand| {
            let message = self.unset_message(operand, locals);
            needs.push(match terminator {
                Terminator::Return(_) => {
                    let returned = match self.types.get(self.return_ty) {
                        Some(Type::Future(item)) => *item,
                        _ => self.return_ty,
                    };
                    let accepts = self.holds_undefined(returned);
                    Need { accepts, message }
                }
                Terminator::Call {
                    callee: Callee::Op(value, _),
                    dest,
                    ..
                } => {
                    let slot = locals.get(dest.index()).map(|decl| decl.ty);
                    self.value_need(locals, value, operand, slot)
                }
                Terminator::Call { callee, args, .. } => {
                    match args.iter().position(|arg| std::ptr::eq(arg, operand)) {
                        Some(place) => self.argument_need(locals, callee, place, message),
                        None => Need {
                            accepts: false,
                            message,
                        },
                    }
                }
                Terminator::Goto(_)
                | Terminator::Await { .. }
                | Terminator::Switch { .. }
                | Terminator::Match { .. }
                | Terminator::Throw(_) => Need {
                    accepts: false,
                    message,
                },
            });
        });
        needs
    }

    /// What `statement` says when the object it stores into is missing.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "no other statement stores into a field"
    )]
    fn storing(&self, statement: &Statement) -> String {
        match statement {
            Statement::AssignPlace {
                place: Place::Field { field, .. },
                ..
            } => self.setting(*field),
            _ => self.read_early(None),
        }
    }

    /// What argument `place` of a call of `callee` needs.
    fn argument_need(
        &mut self,
        locals: &[LocalDecl],
        callee: &Callee,
        place: usize,
        message: String,
    ) -> Need {
        let slot = match callee {
            Callee::Static(function, _) => {
                if place == 0
                    && let Some(method) = self.program.methods.get(function)
                {
                    return Need {
                        accepts: false,
                        message: self.reading(*method),
                    };
                }
                let params = self.program.params.get(function);
                params.and_then(|types| types.get(place)).copied()
            }
            Callee::BaseInit(function) => {
                // The instance comes first, and is no parameter.
                let params = self.program.params.get(function);
                place
                    .checked_sub(1)
                    .and_then(|at| params.and_then(|types| types.get(at)).copied())
            }
            Callee::Indirect(function) => {
                let ty = function
                    .place()
                    .and_then(|found| self.place_ty(locals, found));
                match ty.and_then(|found| self.types.get(found)) {
                    Some(Type::Function(signature)) => signature.params.get(place).copied(),
                    _ => None,
                }
            }
            Callee::Builtin(crate::BuiltinFn::ConsoleLog { .. }) => {
                return Need {
                    accepts: self.hands_on,
                    message,
                };
            }
            Callee::Builtin(_) | Callee::Op(..) => None,
        };
        let accepts = slot.is_some_and(|ty| self.holds_undefined(ty));
        Need { accepts, message }
    }

    /// What `operand` of `value` needs, `slot` being the type of the place the
    /// result goes to.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other operation needs the value"
    )]
    fn value_need(
        &mut self,
        locals: &[LocalDecl],
        value: &Rvalue,
        operand: &Operand,
        slot: Option<TypeId>,
    ) -> Need {
        let is = |other: &Operand| std::ptr::eq(other, operand);
        let into_slot = slot.is_some_and(|ty| self.holds_undefined(ty));
        let inside = |types: &TypeInterner| match slot.and_then(|ty| types.get(ty)) {
            Some(Type::List(item) | Type::Set(item) | Type::Dict(_, item)) => Some(*item),
            _ => None,
        };
        let element = inside(self.types).is_some_and(|ty| self.holds_undefined(ty));
        let mut message = self.unset_message(operand, locals);
        let accepts = match value {
            Rvalue::Use(_) | Rvalue::StoreBack(_) => into_slot,
            Rvalue::GlobalSet { global, .. } => {
                let index = usize::try_from(*global).unwrap_or(usize::MAX);
                let ty = self.program.globals.get(index).copied();
                ty.is_some_and(|found| self.holds_undefined(found))
            }
            Rvalue::PresentValue { .. }
            | Rvalue::TypeofValue { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::JsonStringify { .. }
            | Rvalue::ConsoleText { .. }
            | Rvalue::Unary {
                op: UnaryOp::Not, ..
            }
            | Rvalue::Binary {
                op: BinOp::Eq | BinOp::NotEq | BinOp::JsStrictEq | BinOp::JsStrictNotEq,
                ..
            }
            | Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool | PrimitiveCastOp::ToString,
                ..
            } => true,
            Rvalue::InstanceOf { value: tested, .. } => is(tested),
            // The closure shares the binding: it reads nothing yet.
            Rvalue::Closure { .. } => operand.local().is_some(),
            Rvalue::OptionalCoalesce { optional, .. }
            | Rvalue::OptionalDefault { optional, .. } => is(optional) || into_slot,
            Rvalue::OptionalField { receiver, .. }
            | Rvalue::OptionalIndex { receiver, .. }
            | Rvalue::OptionalMethod { receiver, .. } => is(receiver),
            Rvalue::UnknownCast { target, .. } => self.holds_undefined(*target),
            Rvalue::List(_) | Rvalue::Set(_) => element,
            Rvalue::Dict(entries) => {
                let key = entries
                    .iter()
                    .find(|(_, item)| is(item))
                    .map(|(key, _)| key);
                let property = slot.zip(key).and_then(|(ty, name)| {
                    let field = self.program.property(self.types, ty, name)?;
                    self.program.field(self.types, ty, field)
                });
                let into_field = property.is_some_and(|(ty, _)| self.holds_undefined(ty));
                key.is_some() && (element || into_field)
            }
            Rvalue::Tuple(items) => {
                let at = items.iter().position(is);
                let ty = match slot.and_then(|ty| self.types.get(ty)) {
                    Some(Type::Tuple(types)) => at.and_then(|place| types.get(place)).copied(),
                    _ => None,
                };
                ty.is_some_and(|found| self.holds_undefined(found))
            }
            Rvalue::Struct { fields, .. } => {
                let name = fields
                    .iter()
                    .find(|(_, item)| is(item))
                    .map(|(name, _)| *name);
                let ty = slot
                    .zip(name)
                    .and_then(|(ty, field)| self.program.field(self.types, ty, field));
                ty.is_some_and(|(found, _)| self.holds_undefined(found))
            }
            Rvalue::UnionMethod {
                receiver, method, ..
            }
            | Rvalue::BoundMethod {
                receiver, method, ..
            } => {
                if is(receiver) {
                    message = self.reading(*method);
                }
                false
            }
            _ => false,
        };
        Need {
            accepts: accepts && self.hands_on,
            message,
        }
    }

    /// Whether a place of type `ty` holds `undefined`.
    fn holds_undefined(&self, ty: TypeId) -> bool {
        self.hands_on
            && match self.types.get(ty) {
                Some(
                    Type::Optional(_, Absence::Undefined)
                    | Type::None(Absence::Undefined)
                    | Type::Unknown,
                ) => true,
                Some(Type::Mapped(base)) => self.holds_undefined(*base),
                Some(Type::Union(arms)) => arms.iter().any(|arm| self.holds_undefined(*arm)),
                _ => false,
            }
    }

    /// The type `place` is stored at, where it is known.
    fn place_ty(&mut self, locals: &[LocalDecl], place: &Place) -> Option<TypeId> {
        let local = |id: LocalId| locals.get(id.index()).map(|decl| decl.ty);
        let global = |id: u32| {
            let index = usize::try_from(id).unwrap_or(usize::MAX);
            self.program.globals.get(index).copied()
        };
        let (base, field) = match place {
            Place::Local(found) => return local(*found),
            Place::Field { base, field } => (local(*base)?, Some(*field)),
            Place::Index { base, .. } => (local(*base)?, None),
            Place::Global { base, projection } => match projection {
                GlobalProjection::Field(field) => (global(*base)?, Some(*field)),
                GlobalProjection::Index { .. } => (global(*base)?, None),
            },
        };
        if let Some(name) = field {
            return self.program.field(self.types, base, name).map(|(ty, _)| ty);
        }
        match self.types.get(base) {
            Some(Type::List(item) | Type::Dict(_, item)) => Some(*item),
            _ => None,
        }
    }

    /// The `TypeError` of reading `member` of `undefined`.
    fn reading(&self, member: Symbol) -> String {
        let name = self.program.name(member);
        if self.hands_on {
            format!("Cannot read properties of undefined (reading '{name}')")
        } else {
            self.read_early(None)
        }
    }

    /// The `TypeError` of setting `member` of `undefined`.
    fn setting(&self, member: Symbol) -> String {
        let name = self.program.name(member);
        format!("Cannot set properties of undefined (setting '{name}')")
    }

    /// What a read that cannot hand `undefined` on says.
    fn read_early(&self, member: Option<Symbol>) -> String {
        let name = member.map_or("value", |found| self.program.name(found));
        format!("`{name}` was read before it was assigned")
    }

    /// [`Self::read_early`] of what `operand` reads.
    fn unset_message(&self, operand: &Operand, locals: &[LocalDecl]) -> String {
        let name = match operand.place() {
            Some(Place::Field { field, .. }) => Some(*field),
            Some(Place::Local(local)) => match locals.get(local.index()).map(|decl| decl.kind) {
                Some(LocalKind::UserBinding(name)) => Some(name),
                _ => None,
            },
            Some(Place::Index { .. } | Place::Global { .. }) | None => None,
        };
        self.read_early(name)
    }
}

/// The values taken out ahead of one statement or terminator.
struct TakenOut<'a> {
    /// The locals of the body.
    locals: &'a mut Vec<LocalDecl>,
    /// Where the statement is in the source.
    span: Span,
    /// The checks, in order.
    checks: Vec<Check>,
}

impl TakenOut<'_> {
    /// Adds the check that takes the value of type `ty` out of `read`, and answers
    /// the temporary that holds it.
    fn take_out(&mut self, read: Operand, ty: TypeId, message: &str) -> Result<LocalId, String> {
        let dest = push_temp(self.locals, ty, self.span)?;
        self.checks.push(Check {
            op: Rvalue::PresentValue {
                value: read,
                message: message.to_owned().into(),
            },
            ty: Some(ty),
            dest,
        });
        Ok(dest)
    }
}
