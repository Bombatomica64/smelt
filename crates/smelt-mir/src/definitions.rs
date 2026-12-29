//! What defines the text in each variable of a program, read off its bodies.
//!
//! Every way a variable takes a value is one *definition* ([`Definitions`]), which says
//! where the text of that value comes from ([`Made`]). In which order the definitions
//! run, and how often, is not in them: what a pass concludes from them holds for every
//! run.
//!
//! A read after a test for some texts gives one of those ([`tested_texts`]).
//!
//! A variable is a local, what a function returns, a module's `let`, or a property of a
//! record where [`crate::text_fields`] follows it ([`record_fields`]).

use std::collections::{HashMap, HashSet};

use smelt_hir::{
    Base64Op, CryptoOp, HashOp, HostModuleOp, Language, PathOp, PrimitiveCastOp, StaticMember,
    StringNormalizeForm, Symbol, Type, TypeId,
};

use crate::branch_facts::At;
use crate::closure_sites::SiteLookup;
use crate::opt::shared_locals::SharedLocals;
use crate::text_fields::TextFields;
use crate::{
    BodyOwner, Callee, Constant, FuncId, GlobalProjection, HirOrigin, LocalId, Mir, MirBody,
    MirFunction, MirGlobalInit, Operand, Place, Rvalue, Statement, Terminator,
};

/// What the program puts in the properties of its records.
mod record_fields;
/// Which texts a test found a local to be one of.
mod tested_texts;

use tested_texts::{TestedTexts, tested_texts};

/// The encodings of a digest whose alphabet has no `%`. Node has others, `latin1`
/// among them, that write any character.
const PLAIN_ENCODINGS: [&str; 3] = ["hex", "base64", "base64url"];

/// A variable whose values are followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Slot {
    /// A local of a body.
    Local(BodyOwner, LocalId),
    /// What a function returns, or what the promise it returns settles to.
    Answer(FuncId),
    /// A module-level `let`, by its index.
    Global(u32),
    /// A property of a record, by the names of both.
    Field(Symbol, Symbol),
}

/// One thing the text of a value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Source<'mir> {
    /// What a variable holds.
    Slot(Slot),
    /// A text written in the program.
    Text(&'mir str),
    /// Nothing more: the texts are given beside it, and the value is one of this
    /// variable, with the union that is declared for it.
    Tested(Slot),
    /// Code outside the program, which gives a parameter a value of its declared type.
    Caller,
}

/// Where the text of a value comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Made<'mir> {
    /// Only from these: the value holds no text when there is none.
    Of(Vec<Source<'mir>>),
    /// From anywhere.
    Anything,
}

impl Made<'_> {
    /// A value without a text to follow.
    const NO_TEXT: Self = Self::Of(Vec::new());

    /// A value whose text comes from where that of `self` and that of `other` do.
    fn with(self, other: Self) -> Self {
        match (self, other) {
            (Self::Of(mut sources), Self::Of(more)) => {
                sources.extend(more);
                Self::Of(sources)
            }
            (Self::Anything, _) | (_, Self::Anything) => Self::Anything,
        }
    }
}

/// How far a text is followed.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Follow<'mir> {
    /// By its characters: a slice of a text comes from that text, and two texts put
    /// together come from both.
    Characters,
    /// As a whole, in these properties too: what is made of a text is another text.
    Whole(&'mir TextFields),
}

/// Every definition of every variable. One without a definition is given its value
/// where nothing sees it.
#[derive(Debug, Default)]
pub(crate) struct Definitions<'mir>(pub(crate) HashMap<Slot, Vec<Made<'mir>>>);

impl<'mir> Definitions<'mir> {
    /// `slot` may be given a value that is `made`.
    fn add(&mut self, slot: Slot, made: Made<'mir>) {
        self.0.entry(slot).or_default().push(made);
    }
}

/// Every definition of the variables of `mir`, with texts followed as `follow` says.
pub(crate) fn of_mir<'mir>(mir: &'mir Mir, follow: Follow<'mir>) -> Definitions<'mir> {
    let mut found = Definitions::default();
    // A test compares whole texts.
    let shared = matches!(follow, Follow::Whole(_)).then(|| SharedLocals::of(mir));
    let classes = classes_as_values(mir);
    let called: HashSet<FuncId> = mir
        .functions
        .iter()
        .filter(|function| {
            let constructs = |class| classes.as_ref().is_some_and(|all| !all.contains(class));
            calls_are_direct(function)
                || function.language == Language::TypeScript
                    && matches!(&function.origin, HirOrigin::ClassConstructor { class, .. } if constructs(class))
        })
        .map(|function| function.id)
        .collect();
    for (index, global) in mir.globals.iter().enumerate() {
        if let Ok(slot) = u32::try_from(index) {
            let made = match &global.init {
                MirGlobalInit::Constant(constant) => of_constant(constant, follow),
                MirGlobalInit::Call(function) => answer(mir, *function),
            };
            found.add(Slot::Global(slot), made);
        }
    }
    for body in mir.bodies() {
        define_parameters(mir, body, &called, &mut found);
        let mut reader = Reader::new(mir, body, follow);
        let own_tests = shared
            .as_ref()
            .and_then(|program| tested_texts(mir, body, program));
        let mut define = |at_place: &Reader<'mir>, at| match at {
            At::Statement(statement) => define_by_statement(at_place, statement, &mut found),
            At::End(terminator) => define_by_terminator(at_place, terminator, &called, &mut found),
        };
        for block in body.blocks {
            if let Some(tests) = &own_tests {
                tests.walk(block, &mut |at, tested| {
                    reader.tested.clone_from(tested);
                    define(&reader, at);
                });
                continue;
            }
            for statement in &block.statements {
                define(&reader, At::Statement(statement));
            }
            if let Some(terminator) = &block.terminator {
                define(&reader, At::End(terminator));
            }
        }
    }
    define_captures(mir, &mut found);
    if let Follow::Whole(fields) = follow {
        // An object may come from code outside, with a value of the declared type.
        for ((record, field), _) in fields.unions() {
            found.add(Slot::Field(record, field), Made::Of(vec![Source::Caller]));
        }
    }
    found
}

/// Whether every call of `function` in the program is a direct one. A method can be
/// called through an interface or a subclass (`integer_range::parameters`).
pub(crate) fn calls_are_direct(function: &MirFunction) -> bool {
    matches!(function.origin, HirOrigin::Body(_))
        && function.language == Language::TypeScript
        && !function.is_generator
        && !function.is_test
}

/// The classes the program has as values, which code that does not know the class can
/// construct. `None` when it reads one that is not known here.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "two operations give a class; every other one gives something else"
)]
fn classes_as_values(mir: &Mir) -> Option<HashSet<Symbol>> {
    let mut found = HashSet::new();
    let blocks = mir.bodies().flat_map(|body| body.blocks);
    for value in blocks.flat_map(crate::BasicBlock::values) {
        match value {
            Rvalue::ClassValue { class, .. } => {
                found.insert(*class);
            }
            Rvalue::StaticDispatch {
                member: StaticMember::ClassValue | StaticMember::Construct,
                ..
            } => return None,
            _ => {}
        }
    }
    Some(found)
}

/// A value whose text is that of `slot`.
fn of_slot<'mir>(slot: Slot) -> Made<'mir> {
    Made::Of(vec![Source::Slot(slot)])
}

/// What `function` returns. A generator returns the object that runs it.
fn answer(mir: &Mir, function: FuncId) -> Made<'static> {
    match mir.function(function) {
        Some(found) if !found.is_generator => of_slot(Slot::Answer(function)),
        _ => Made::Anything,
    }
}

/// The values the parameters of `body` get from calls that are not in the program, or
/// not known.
fn define_parameters(
    mir: &Mir,
    body: MirBody<'_>,
    called: &HashSet<FuncId>,
    found: &mut Definitions<'_>,
) {
    let function = match body.owner {
        BodyOwner::Function(id) if called.contains(&id) => mir.function(id),
        BodyOwner::Function(_) | BodyOwner::Closure(_) => None,
    };
    for (position, param) in body.params.iter().enumerate() {
        let made = match function {
            Some(known) if known.rest == Some(position) => Made::Anything,
            Some(known) if mir.private_functions.contains(&known.id) => continue,
            Some(_) => Made::Of(vec![Source::Caller]),
            None => Made::Anything,
        };
        found.add(Slot::Local(body.owner, *param), made);
    }
}

/// Each variable a closure captures, as the closure names it and as the body around does
/// (`None` where that body is not known). The two are one variable.
pub(crate) fn captures(mir: &Mir) -> impl Iterator<Item = (Slot, Option<Slot>)> + '_ {
    let sites = mir.closures.iter().zip(mir.closure_sites());
    sites.flat_map(|(closure, site)| {
        let captures = closure.captures.iter().enumerate();
        captures.filter_map(move |(position, capture)| {
            let inside = Slot::Local(BodyOwner::Closure(closure.id), capture.target_local?);
            let around = match &site {
                SiteLookup::One(made) => made
                    .captures
                    .get(position)
                    .and_then(Operand::local)
                    .map(|local| Slot::Local(made.owner, local)),
                SiteLookup::Unconstructed | SiteLookup::Many => None,
            };
            Some((inside, around))
        })
    })
}

/// What a closure writes to a captured variable, the body around it reads, and the
/// other way round.
fn define_captures(mir: &Mir, found: &mut Definitions<'_>) {
    for (inside, around) in captures(mir) {
        let Some(outside) = around else {
            found.add(inside, Made::Anything);
            continue;
        };
        found.add(inside, of_slot(outside));
        found.add(outside, of_slot(inside));
    }
}

/// The definitions `statement` makes.
fn define_by_statement<'mir>(
    reader: &Reader<'mir>,
    statement: &'mir Statement,
    found: &mut Definitions<'mir>,
) {
    match statement {
        Statement::Assign { dest, value }
        | Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        } => {
            found.add(reader.slot(*dest), reader.value(value));
            reader.make(value, reader.local_ty(*dest), found);
        }
        Statement::DictEntryUpdate { base, current, .. } => {
            found.add(reader.slot(*current), Made::Anything);
            reader.change(reader.local_ty(*base), found);
        }
        Statement::AssignPlace { place, value } => reader.write(place, value, found),
        Statement::StorageLive(_) => {}
    }
    if let Some(value) = statement.value() {
        define_global(reader, value, found);
    }
}

/// The definition of a module's `let` that `value` makes.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "two operations store in a module variable; no other one does"
)]
fn define_global<'mir>(reader: &Reader<'mir>, value: &'mir Rvalue, found: &mut Definitions<'mir>) {
    let (global, made) = match value {
        Rvalue::GlobalSet {
            global,
            value: stored,
        } => (global, reader.operand(stored)),
        Rvalue::GlobalTextPush { global, piece } => (global, reader.part(piece)),
        _ => return,
    };
    found.add(Slot::Global(*global), made);
}

/// The definitions `terminator` makes: the results of calls, the arguments they pass,
/// and what the body returns.
fn define_by_terminator<'mir>(
    reader: &Reader<'mir>,
    terminator: &'mir Terminator,
    called: &HashSet<FuncId>,
    found: &mut Definitions<'mir>,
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
                    pass_arguments(reader, *function, args, called.contains(function), found);
                    answer(reader.mir, *function)
                }
                Callee::Op(value, _) => {
                    define_global(reader, value, found);
                    reader.make(value, reader.local_ty(*dest), found);
                    reader.value(value)
                }
                Callee::BaseInit(function) => {
                    pass_arguments(reader, *function, args, called.contains(function), found);
                    Made::Anything
                }
                Callee::Indirect(_) | Callee::Builtin(_) => Made::Anything,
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
            reader.hand(value, reader.return_ty(), found);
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
/// leaves out is `undefined`. Where it is not `followed`, the parameters have values from
/// elsewhere, and only the properties of the objects it passes are defined.
fn pass_arguments<'mir>(
    reader: &Reader<'mir>,
    function: FuncId,
    args: &'mir [Operand],
    followed: bool,
    found: &mut Definitions<'mir>,
) {
    let Some(callee) = reader.mir.function(function) else {
        return;
    };
    for (position, param) in callee.params.iter().enumerate() {
        if let Some(arg) = args.get(position) {
            let declared = callee.locals.get(param.index()).map(|decl| decl.ty);
            reader.hand(arg, declared, found);
        }
        if !followed {
            continue;
        }
        let made = args
            .get(position)
            .map_or(Made::NO_TEXT, |arg| reader.operand(arg));
        found.add(Slot::Local(BodyOwner::Function(function), *param), made);
    }
}

/// Where the text of a constant comes from. One that UTF-8 cannot spell is only told
/// by its characters.
fn of_constant<'mir>(constant: &'mir Constant, follow: Follow<'_>) -> Made<'mir> {
    match constant {
        Constant::String(text) | Constant::Variant(_, text) => Made::Of(vec![Source::Text(text)]),
        Constant::StringUnits(units)
            if matches!(follow, Follow::Characters) && !units.contains(&u16::from(b'%')) =>
        {
            Made::NO_TEXT
        }
        Constant::Bool(_)
        | Constant::Int(_)
        | Constant::Float(_)
        | Constant::BigInt(_)
        | Constant::PyInt(_)
        | Constant::Undefined
        | Constant::None => Made::NO_TEXT,
        Constant::StringUnits(_) | Constant::Symbol(_) => Made::Anything,
    }
}

/// Reads the values of one body.
pub(crate) struct Reader<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// How far a text is followed.
    follow: Follow<'mir>,
    /// The properties that are followed.
    fields: Option<&'mir TextFields>,
    /// What each temporary that is assigned once and read once is assigned.
    temps: HashMap<LocalId, &'mir Rvalue>,
    /// What tests found where the reader is.
    tested: TestedTexts<'mir>,
}

impl<'mir> Reader<'mir> {
    /// The reader of `body`.
    pub(crate) fn new(mir: &'mir Mir, body: MirBody<'mir>, follow: Follow<'mir>) -> Self {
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
        Self {
            mir,
            body,
            follow,
            fields: match follow {
                Follow::Characters => None,
                Follow::Whole(fields) => Some(fields),
            },
            temps,
            tested: TestedTexts::default(),
        }
    }

    /// The type of what the body returns.
    fn return_ty(&self) -> Option<TypeId> {
        match self.body.owner {
            BodyOwner::Function(id) => self.mir.function(id).map(|own| own.return_ty),
            BodyOwner::Closure(id) => self.mir.closure(id).map(|own| own.return_ty),
        }
    }

    /// The variable `local` of the body.
    const fn slot(&self, local: LocalId) -> Slot {
        Slot::Local(self.body.owner, local)
    }

    /// Whether every value of `ty` is a primitive written without a `%`: all are but
    /// strings and symbols.
    fn has_no_text(&self, ty: TypeId) -> bool {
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
            Some(Type::Optional(inner, _)) => self.has_no_text(*inner),
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.has_no_text(*arm)),
            _ => false,
        }
    }

    /// Where the text of `operand` comes from.
    pub(crate) fn operand(&self, operand: &'mir Operand) -> Made<'mir> {
        let place = match operand {
            Operand::Const(constant) => return of_constant(constant, self.follow),
            Operand::Copy(place) | Operand::Move(place) => place,
        };
        if crate::int_bools::place_ty(self.mir, self.body, place)
            .is_some_and(|ty| self.has_no_text(ty))
        {
            return Made::NO_TEXT;
        }
        match place {
            Place::Local(local) => self.local(*local),
            Place::Index { base, .. } => self.element(*base),
            Place::Field { base, field } => self.property(self.local_ty(*base), *field),
            Place::Global {
                base,
                projection: GlobalProjection::Field(field),
            } => self.property(self.mir.global(*base).map(|global| global.ty), *field),
            Place::Global {
                projection: GlobalProjection::Index { .. },
                ..
            } => Made::Anything,
        }
    }

    /// Where the text of `local` comes from.
    fn local(&self, local: LocalId) -> Made<'mir> {
        let slot = self.slot(local);
        let Some(tested) = self.tested.of(local) else {
            return of_slot(slot);
        };
        let texts = tested.iter().map(|text| Source::Text(text));
        Made::Of(texts.chain([Source::Tested(slot)]).collect())
    }

    /// Where the text of an element of `base` comes from: a character of a string is
    /// one of its own, and a typed array holds numbers.
    fn element(&self, base: LocalId) -> Made<'mir> {
        let types = &self.mir.types;
        let held = self
            .body
            .local_decl(base)
            .map(|decl| smelt_hir::type_normalize::peel_optional(types, decl.ty).0)
            .and_then(|ty| types.get(ty));
        match held {
            Some(ty) if ty.is_text() && matches!(self.follow, Follow::Characters) => {
                of_slot(self.slot(base))
            }
            Some(Type::Class { name, .. })
                if self
                    .mir
                    .symbols
                    .get(*name)
                    .is_some_and(smelt_stdlib::is_typed_array_class_name) =>
            {
                Made::NO_TEXT
            }
            _ => Made::Anything,
        }
    }

    /// Where the text of all of `operands` together comes from.
    fn all(&self, operands: impl IntoIterator<Item = &'mir Operand>) -> Made<'mir> {
        operands.into_iter().fold(Made::NO_TEXT, |made, operand| {
            made.with(self.operand(operand))
        })
    }

    /// Where the texts in the list `items` come from. A list that something else holds
    /// may be given others, so only a temporary the read uses up is followed.
    fn items(&self, items: &'mir Operand) -> Made<'mir> {
        let types = &self.mir.types;
        if let Some(Type::List(item)) =
            crate::int_bools::operand_ty(self.mir, self.body, items).and_then(|ty| types.get(ty))
            && self.has_no_text(*item)
        {
            return Made::NO_TEXT;
        }
        match items.local().and_then(|local| self.temps.get(&local)) {
            Some(Rvalue::List(values)) => self.all(values),
            Some(Rvalue::StringSplit { haystack, .. } | Rvalue::StringChars { haystack, .. }) => {
                self.operand(haystack)
            }
            _ => Made::Anything,
        }
    }

    /// Where the text of `operand` comes from, for a text that is made of it.
    fn part(&self, operand: &'mir Operand) -> Made<'mir> {
        match self.follow {
            Follow::Characters => self.operand(operand),
            Follow::Whole(_) => Made::Anything,
        }
    }

    /// Where the text of `value` comes from.
    fn value(&self, value: &'mir Rvalue) -> Made<'mir> {
        if let Rvalue::Use(operand)
        | Rvalue::Await(operand)
        | Rvalue::GlobalSet { value: operand, .. }
        | Rvalue::PresentValue { value: operand, .. } = value
        {
            return self.operand(operand);
        }
        if let Rvalue::OptionalCoalesce { optional, fallback }
        | Rvalue::OptionalDefault { optional, fallback } = value
        {
            return self.operand(optional).with(self.operand(fallback));
        }
        if let Rvalue::GlobalGet { global } = value {
            return of_slot(Slot::Global(*global));
        }
        match self.follow {
            Follow::Characters => self.characters(value),
            Follow::Whole(_) => Made::Anything,
        }
    }

    /// Where the characters of `value`, which is made of its operands, come from.
    fn characters(&self, value: &'mir Rvalue) -> Made<'mir> {
        if Self::writes_plain_text(value) {
            return Made::NO_TEXT;
        }
        // Every character is one of the operand's, or none of them is a `%`.
        if let Rvalue::UnknownCast { value: operand, .. }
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
        if let Rvalue::HostModuleCall {
            op: HostModuleOp::Hash(HashOp::DigestText),
            args,
        } = value
        {
            return matches!(
                args.get(1),
                Some(Operand::Const(Constant::String(encoding)))
                    if PLAIN_ENCODINGS.contains(&encoding.as_str())
            );
        }
        matches!(
            value,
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
                }
        )
    }
}
