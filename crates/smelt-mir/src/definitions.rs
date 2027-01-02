//! What the program puts in each of its places ([`crate::places`]), read off its bodies.
//!
//! Every way a place takes a value is one *definition*. In which order the definitions
//! run, and how often, is not in them: what a pass concludes from them holds for every
//! run.
//!
//! A read after a test for some texts gives one of those ([`tested_texts`]).

use std::collections::HashMap;

use smelt_hir::literal_texts::TextUnion;
use smelt_hir::{
    Base64Op, CryptoOp, HashOp, HostModuleOp, PathOp, PrimitiveCastOp, StringNormalizeForm, Symbol,
    Type, TypeArgumentValue, TypeId,
};

use crate::branch_facts::At;
use crate::int_bools::field_ty;
use crate::opt::shared_locals::SharedLocals;
use crate::places::{PlaceId, Places, Scope, Seen, Slot, UNKNOWN_TYPE, Way};
use crate::stray_properties::PropertyKey;
use crate::{
    BlockId, BodyOwner, BuiltinFn, Callee, Constant, FuncId, GlobalProjection, HirOrigin, LocalId,
    Mir, MirBody, MirFunction, Operand, Place, Rvalue, Statement, Terminator,
};

/// What holds for a whole program: which methods answer for which, and what code outside
/// can do.
mod declarations;
/// How operations move values.
mod operations;
/// Which texts a test found a local to be one of.
mod tested_texts;

use tested_texts::{TestedTexts, tested_texts};

/// The encodings of a digest whose alphabet has no `%`. Node has others, `latin1`
/// among them, that write any character.
const PLAIN_ENCODINGS: [&str; 3] = ["hex", "base64", "base64url"];

/// How far a text is followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Follow {
    /// By its characters: a slice of a text comes from that text, and two texts put
    /// together come from both.
    Characters,
    /// As a whole: what is made of a text is another text.
    Whole,
}

/// A value the program puts somewhere.
#[derive(Debug, Clone)]
pub(crate) enum Value<'mir> {
    /// What is in a place.
    At(Seen),
    /// What is in a place, found to be one of these texts.
    Tested(Seen, Vec<&'mir str>),
    /// A text written in the program.
    Text(&'mir str),
    /// Each of these may be it.
    Any(Vec<Self>),
    /// One without a text to follow.
    Nothing,
    /// One nobody described.
    Unknown,
}

/// A place that code outside the program puts texts in, with the union each is one of.
type Outside<'mir> = (PlaceId, Option<&'mir TextUnion>);

/// Every definition of every place of a program.
pub(crate) struct Definitions<'mir> {
    /// The places, with those that are open and the texts copied between them.
    pub(crate) places: Places<'mir>,
    /// The texts written in the program, with where each is put.
    pub(crate) texts: Vec<(PlaceId, &'mir str)>,
    /// Each place whose value a test found to be some texts, with the one that is then
    /// given it. The texts are in [`Self::texts`].
    pub(crate) tested: Vec<(PlaceId, PlaceId)>,
    /// The union each place is declared with, if it is with one.
    pub(crate) declared: Vec<(PlaceId, &'mir TextUnion)>,
    /// The places that code outside the program puts texts in, with the union each of
    /// those is one of. Without one it is any.
    pub(crate) outside: Vec<Outside<'mir>>,
}

impl<'mir> Definitions<'mir> {
    /// Those of `mir`, with texts followed as `follow` says.
    pub(crate) fn of(mir: &'mir Mir, follow: Follow) -> Self {
        let mut found = Self {
            places: Places::new(mir, follow),
            texts: Vec::new(),
            tested: Vec::new(),
            declared: Vec::new(),
            outside: Vec::new(),
        };
        // A test compares whole texts.
        let shared = (follow == Follow::Whole).then(|| SharedLocals::of(mir));
        for body in mir.bodies() {
            let mut reader = Reader::new(mir, body, follow, &mut found);
            let tested_here = shared
                .as_ref()
                .and_then(|program| tested_texts(mir, body, program));
            for block in body.blocks {
                if let Some(tests) = &tested_here {
                    tests.walk(block, &mut |at, tested| {
                        reader.tested.clone_from(tested);
                        reader.read(at, block.id);
                    });
                    continue;
                }
                for statement in &block.statements {
                    reader.read(At::Statement(statement), block.id);
                }
                if let Some(terminator) = &block.terminator {
                    reader.read(At::End(terminator), block.id);
                }
            }
        }
        found.declare(mir, follow);
        found.places.settle();
        found
    }

    /// Puts `value` in `to`.
    fn give(&mut self, value: Value<'mir>, to: &Seen) {
        match value {
            Value::At(from) => self.places.meet(Way::Given, &from, to),
            Value::Tested(from, texts) => {
                let target = self.places.place_of(to);
                self.tested.push((self.places.place_of(&from), target));
                for text in texts {
                    self.give(Value::Text(text), to);
                }
            }
            Value::Text(text) => match self.places.kind_of(to) {
                Some(held) if self.places.is_followed(held) => {
                    self.texts.push((self.places.place_of(to), text));
                }
                Some(Type::Union(arms)) => {
                    for position in 0..arms.len() {
                        if let Some(arm) = self.places.part_of(to, position)
                            && self.places.holds_followed(self.places.place_of(&arm))
                        {
                            self.give(Value::Text(text), &arm);
                        }
                    }
                }
                _ => self.places.open_seen(to),
            },
            Value::Any(several) => {
                for one in several {
                    self.give(one, to);
                }
            }
            Value::Nothing => {}
            Value::Unknown => self.places.open_seen(to),
        }
    }

    /// Hands `value` to something that may do anything with it. A text is only read.
    fn leak(&mut self, value: &Value<'mir>) {
        match value {
            Value::At(seen) if !self.places.holds_followed(self.places.place_of(seen)) => {
                self.places.open_seen(seen);
            }
            Value::Any(several) => {
                for one in several {
                    self.leak(one);
                }
            }
            Value::At(_) | Value::Tested(..) | Value::Text(_) | Value::Nothing | Value::Unknown => {
            }
        }
    }
}

/// Reads one body.
pub(crate) struct Reader<'run, 'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body.
    body: MirBody<'mir>,
    /// How far a text is followed.
    follow: Follow,
    /// What each temporary that is assigned once and read once is assigned.
    temps: HashMap<LocalId, &'mir Rvalue>,
    /// What tests found where the reader is.
    tested: TestedTexts<'mir>,
    /// What is read so far.
    found: &'run mut Definitions<'mir>,
}

impl<'run, 'mir> Reader<'run, 'mir> {
    /// The reader of `body`, which adds to `found`.
    pub(crate) fn new(
        mir: &'mir Mir,
        body: MirBody<'mir>,
        follow: Follow,
        found: &'run mut Definitions<'mir>,
    ) -> Self {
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
            temps,
            tested: TestedTexts::default(),
            found,
        }
    }

    /// The place of `local`.
    fn local(&mut self, local: LocalId) -> Option<Seen> {
        let ty = self.body.local_decl(local)?.ty;
        Some(
            self.found
                .places
                .slot(Slot::Local(self.body.owner, local), ty)
                .into(),
        )
    }

    /// The place of `local`, which is read. A literal that is read once is written then:
    /// where it goes may say what it is.
    fn read_local(&mut self, local: LocalId) -> Option<Seen> {
        let seen = self.local(local)?;
        if let Some(Rvalue::Dict(entries)) = self.temps.get(&local) {
            self.fill(entries, &seen);
        }
        Some(seen)
    }

    /// The place of the module variable `global`.
    fn global(&mut self, global: u32) -> Option<Seen> {
        let ty = self.mir.global(global)?.ty;
        Some(self.found.places.slot(Slot::Global(global), ty).into())
    }

    /// The place of what the body returns, and whether the caller gets a promise of it.
    fn answer(&mut self) -> Option<(Seen, bool)> {
        let (ty, is_async) = match self.body.owner {
            BodyOwner::Function(id) => {
                let own = self.mir.function(id)?;
                (own.return_ty, own.is_async)
            }
            BodyOwner::Closure(id) => {
                let own = self.mir.closure(id)?;
                (own.return_ty, own.is_async)
            }
        };
        let place = self.found.places.slot(Slot::Answer(self.body.owner), ty);
        Some((place.into(), is_async))
    }

    /// What `operand` is.
    pub(crate) fn operand(&mut self, operand: &'mir Operand) -> Value<'mir> {
        let place = match operand {
            Operand::Const(constant) => return of_constant(constant, self.follow),
            Operand::Copy(place) | Operand::Move(place) => place,
        };
        if let Place::Local(local) = place
            && let Some(texts) = self.tested.of(*local)
        {
            let found = texts.iter().copied().collect();
            return self
                .local(*local)
                .map_or(Value::Unknown, |seen| Value::Tested(seen, found));
        }
        if self.follow == Follow::Characters
            && let Place::Index { base, .. } = place
            && let Some(held) = self.local(*base)
            && self.found.places.kind_of(&held).is_some_and(Type::is_text)
        {
            // A character of a string is one of its own.
            return Value::At(held);
        }
        self.places_at(place).map_or(Value::Unknown, |mut several| {
            if several.len() == 1 {
                several.pop().map_or(Value::Nothing, Value::At)
            } else {
                Value::Any(several.into_iter().map(Value::At).collect())
            }
        })
    }

    /// The places that `place` can be: one for each type of object it is a part of.
    /// `None` when one of them is not known.
    fn places_at(&mut self, place: &'mir Place) -> Option<Vec<Seen>> {
        let (object, key) = match place {
            Place::Local(local) => return Some(vec![self.read_local(*local)?]),
            Place::Field { base, field } => (self.read_local(*base)?, PropertyKey::Field(*field)),
            Place::Index { base, index, .. } => {
                let object = self.read_local(*base)?;
                self.key(index, &object);
                (object, PropertyKey::of_index(index))
            }
            Place::Global { base, projection } => {
                let key = match projection {
                    GlobalProjection::Field(field) => PropertyKey::Field(*field),
                    GlobalProjection::Index { index, .. } => PropertyKey::of_index(index),
                };
                let object = self.global(*base)?;
                if let GlobalProjection::Index { index, .. } = projection {
                    self.key(index, &object);
                }
                (object, key)
            }
        };
        self.parts_at(&object, key)
    }

    /// `index` is looked for among the keys of `object`, if that is a map.
    fn key(&mut self, index: &'mir Operand, object: &Seen) {
        if matches!(self.found.places.kind_of(object), Some(Type::JsMap(..)))
            && let Some(keys) = self.found.places.part_of(object, 0)
        {
            self.give(index, &keys);
        }
    }

    /// The places of what `key` names in `object`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn parts_at(&mut self, object: &Seen, key: PropertyKey<'_>) -> Option<Vec<Seen>> {
        match self.found.places.kind_of(object)? {
            Type::Union(arms) => {
                let mut found: Vec<Seen> = Vec::new();
                for position in 0..arms.len() {
                    let arm = self.found.places.part_of(object, position)?;
                    if !self
                        .found
                        .places
                        .kind_of(&arm)
                        .is_some_and(Type::is_bare_absent)
                    {
                        found.extend(self.parts_at(&arm, key)?);
                    }
                }
                // What tells the objects apart is read at one type.
                if let Some((first, others)) = found.split_first() {
                    for other in others {
                        self.found.places.meet(Way::One, other, first);
                    }
                    if !self.is_one_type(arms, key) {
                        self.found.places.open_text(first);
                    }
                }
                Some(found)
            }
            Type::List(_) => Some(vec![self.found.places.part_of(object, 0)?]),
            Type::Dict(..) | Type::JsMap(..) => Some(vec![self.found.places.part_of(object, 1)?]),
            Type::Class { name, .. } => {
                let is_numbers = self.mir.symbols.get(*name);
                if is_numbers.is_some_and(smelt_stdlib::is_typed_array_class_name) {
                    return Some(Vec::new());
                }
                let field = match key {
                    PropertyKey::Field(field) => field,
                    PropertyKey::Named(_) => {
                        let mut fields = self.found.places.record_fields(*name).into_iter();
                        fields.find(|field| key.names(self.mir, *field))?
                    }
                    PropertyKey::Computed => return None,
                };
                Some(vec![self.found.places.property(object, field)?])
            }
            _ => None,
        }
    }

    /// Whether every object of `arms` declares the property `key` at one type.
    fn is_one_type(&self, arms: &[TypeId], key: PropertyKey<'_>) -> bool {
        let PropertyKey::Field(field) = key else {
            return true;
        };
        let mut types = arms
            .iter()
            .filter_map(|arm| field_ty(self.mir, *arm, field));
        let first = types.next();
        types.all(|ty| Some(ty) == first)
    }

    /// Puts what `operand` is in `to`.
    fn give(&mut self, operand: &'mir Operand, to: &Seen) {
        // A literal is a dictionary until it is stored as a record.
        if let Some(local) = operand.local()
            && let Some(Rvalue::Dict(entries)) = self.temps.get(&local)
            && self.holds_record(to)
        {
            let object = self.arm_of(local, to).unwrap_or_else(|| to.clone());
            return self.fill(entries, &object);
        }
        let value = self.operand(operand);
        self.found.give(value, to);
    }

    /// The arm of the union `to` that a literal built in `local` goes into: the one of
    /// its very type, as for any other value ([`Places::meet`]). Another arm may lack a
    /// property the literal has.
    fn arm_of(&mut self, local: LocalId, to: &Seen) -> Option<Seen> {
        let own = self.body.local_decl(local)?.ty;
        let Some(Type::Union(arms)) = self.found.places.kind_of(to) else {
            return None;
        };
        let position = arms.iter().position(|arm| *arm == own)?;
        self.found.places.part_of(to, position)
    }

    /// Hands `operand` to something that may do anything with it.
    fn leak(&mut self, operand: &'mir Operand) {
        let value = self.operand(operand);
        self.found.leak(&value);
    }

    /// Reads what is at `at` in `block`.
    fn read(&mut self, at: At<'mir>, block: BlockId) {
        // A property is read at one type from all the objects of a union, also where it
        // is only looked at: `event.kind === "paid"`.
        let look = |operand: &'mir Operand| {
            if operand.local().is_none() {
                self.operand(operand);
            }
        };
        match at {
            At::Statement(statement) => {
                if let Some(value) = statement.value() {
                    value.reads(look);
                }
            }
            At::End(terminator) => terminator.reads(look),
        }
        match at {
            At::Statement(statement) => self.statement(statement),
            At::End(terminator) => self.terminator(terminator, block),
        }
    }

    /// Reads `statement`.
    fn statement(&mut self, statement: &'mir Statement) {
        match statement {
            Statement::Assign {
                dest,
                value: Rvalue::Dict(_),
            } if self.temps.contains_key(dest) => {}
            Statement::Assign { dest, value } => {
                if let Some(to) = self.local(*dest) {
                    self.value(value, &to);
                }
            }
            Statement::DictEntryUpdate {
                base,
                index,
                default,
                current,
                value,
            } => {
                self.leak(index);
                self.leak(default);
                for local in [*base, *current] {
                    if let Some(seen) = self.local(local) {
                        self.found.places.open_seen(&seen);
                    }
                }
                if let Some(entry) = self.local(*current) {
                    self.value(value, &entry);
                }
            }
            Statement::AssignPlace { place, value } => {
                if let Some(targets) = self.places_at(place) {
                    for to in targets {
                        self.value(value, &to);
                    }
                } else {
                    // Any part of it may be the one.
                    if let Some(object) = self.object_of(place) {
                        self.found.places.open_seen(&object);
                    }
                    value.reads(|operand| self.leak(operand));
                }
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// The object that `place` is a part of.
    fn object_of(&mut self, place: &Place) -> Option<Seen> {
        match place {
            Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. } => {
                self.local(*base)
            }
            Place::Global { base, .. } => self.global(*base),
        }
    }

    /// Reads `terminator`, which ends `block`.
    fn terminator(&mut self, terminator: &'mir Terminator, block: BlockId) {
        let handler = match terminator {
            Terminator::Call {
                callee,
                args,
                dest,
                unwind,
                ..
            } => {
                if let Some(to) = self.local(*dest) {
                    self.call(callee, args, &to, block);
                }
                unwind
            }
            Terminator::Await {
                future,
                dest,
                unwind,
                ..
            } => {
                if let Some(to) = self.local(*dest) {
                    self.settled(future, &to);
                }
                unwind
            }
            Terminator::Return(value) => return self.returned(value),
            Terminator::Throw(value) => return self.leak(value),
            Terminator::Goto(_) | Terminator::Switch { .. } | Terminator::Match { .. } => return,
        };
        if let Some(thrown) = handler.as_ref().and_then(|edge| edge.exception_local)
            && let Some(seen) = self.local(thrown)
        {
            self.found.places.open_seen(&seen);
        }
    }

    /// Puts what the promise `future` settles to in `to`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn settled(&mut self, future: &'mir Operand, to: &Seen) {
        let promise = match self.operand(future) {
            Value::At(seen)
                if matches!(self.found.places.kind_of(&seen), Some(Type::Future(_))) =>
            {
                seen
            }
            _ => return self.give(future, to),
        };
        if let Some(held) = self.found.places.part_of(&promise, 0) {
            self.found.places.meet(Way::Given, &held, to);
        }
    }

    /// Hands each of `operands` to something that may do anything with it.
    fn leak_all(&mut self, operands: &'mir [Operand]) {
        for operand in operands {
            self.leak(operand);
        }
    }

    /// The body returns `value`.
    fn returned(&mut self, value: &'mir Operand) {
        let Some((to, is_async)) = self.answer() else {
            return;
        };
        if matches!(self.found.places.kind_of(&to), Some(Type::Generator { .. })) {
            if let Some(last) = self.found.places.part_of(&to, 1) {
                self.give(value, &last);
            }
        } else if is_async {
            self.settled(value, &to);
        } else {
            self.give(value, &to);
        }
    }

    /// Reads a call of `callee` with `args`, whose result goes to `to`.
    fn call(&mut self, callee: &'mir Callee, args: &'mir [Operand], to: &Seen, block: BlockId) {
        match callee {
            Callee::Op(value, _) => self.value(value, to),
            Callee::Static(function, stated) => {
                let Some(own) = self.mir.function(*function) else {
                    return;
                };
                let mut bound = self.stated(*function, own, stated, block);
                if matches!(own.origin, HirOrigin::ClassMethod { .. })
                    && let Some((this, receiver)) = own.params.first().zip(args.first())
                    && let Some(declared) = self.parameter(own, *this)
                    && let Value::At(object) = self.operand(receiver)
                {
                    let of_class = self.found.places.bound_by(&declared.into(), &object);
                    bound.extend(of_class.iter().flat_map(|all| all.iter().cloned()));
                }
                self.pass(own, args, &bound, to);
            }
            Callee::BaseInit(function) => {
                let Some(own) = self.mir.function(*function) else {
                    return;
                };
                let Some((object, given)) = args.split_first() else {
                    return;
                };
                self.give(object, to);
                let answer = Slot::Answer(BodyOwner::Function(*function));
                let made = self.found.places.slot(answer, own.return_ty);
                let bound = self.found.places.bound_by(&made.into(), to);
                self.arguments(own, given, bound.as_ref().map_or(&[], |all| all.as_slice()));
            }
            Callee::Indirect(called) => self.call_value(called, args, to),
            Callee::Builtin(builtin) => {
                let is_only_read = match builtin {
                    BuiltinFn::ConsoleLog { .. }
                    | BuiltinFn::ConsoleWrite
                    | BuiltinFn::ConsoleErrorWrite
                    | BuiltinFn::PanicThrow => true,
                    BuiltinFn::ErasedListWriteBack
                    | BuiltinFn::AddPrototypeMember
                    | BuiltinFn::RemovePrototypeMember
                    | BuiltinFn::ListedPrototypeMembers => false,
                };
                if !is_only_read {
                    self.leak_all(args);
                }
                self.found.give(Value::Unknown, to);
            }
        }
    }

    /// The place of the parameter `param` of `own`.
    fn parameter(&mut self, own: &MirFunction, param: LocalId) -> Option<PlaceId> {
        let ty = own.locals.get(param.index())?.ty;
        let slot = Slot::Local(BodyOwner::Function(own.id), param);
        Some(self.found.places.slot(slot, ty))
    }

    /// What the call that ends `block` states the type parameters of `function` to be.
    fn stated(
        &mut self,
        function: FuncId,
        own: &'mir MirFunction,
        stated: &smelt_hir::TypeArguments,
        block: BlockId,
    ) -> Vec<(Symbol, Seen)> {
        let (scope, parameters) = match own.origin {
            HirOrigin::ClassConstructor { class, .. } => (
                Scope::Record(class),
                self.found.places.type_parameters(class),
            ),
            HirOrigin::Body(_)
            | HirOrigin::ClassMethod { .. }
            | HirOrigin::ClassStaticMethod { .. } => {
                (Scope::Function(function), own.type_params.as_slice())
            }
        };
        let mut bound = Vec::new();
        for (position, parameter) in parameters.iter().enumerate() {
            let slot = Slot::Argument(self.body.owner, block, position);
            let declared = self.found.places.parameter(scope, parameter);
            let given = match stated.of(parameter.name) {
                Some(TypeArgumentValue::Resolved(ty)) => self.found.places.slot(slot, ty),
                Some(TypeArgumentValue::Unresolved(_)) | None => {
                    // Whatever it is, nobody follows it.
                    let given = self.found.places.slot(slot, UNKNOWN_TYPE);
                    self.found.places.open(given);
                    given
                }
            };
            self.found.places.instantiate(declared, given);
            bound.push((parameter.name, given.into()));
        }
        bound
    }

    /// Passes `args` to `own`, whose type parameters are `bound`, and its result to
    /// `to`.
    fn pass(
        &mut self,
        own: &'mir MirFunction,
        args: &'mir [Operand],
        bound: &[(Symbol, Seen)],
        to: &Seen,
    ) {
        self.arguments(own, args, bound);
        let slot = Slot::Answer(BodyOwner::Function(own.id));
        let place = self.found.places.slot(slot, own.return_ty);
        let answer = Seen::bound(place, bound);
        if own.is_async
            && matches!(self.found.places.kind_of(to), Some(Type::Future(_)))
            && let Some(settled) = self.found.places.part_of(to, 0)
        {
            self.found.places.meet(Way::One, &answer, &settled);
        } else {
            self.found.places.meet(Way::Given, &answer, to);
        }
    }

    /// Passes `args` to `own`, whose type parameters are `bound`. An argument the
    /// call leaves out is `undefined`.
    fn arguments(
        &mut self,
        own: &'mir MirFunction,
        args: &'mir [Operand],
        bound: &[(Symbol, Seen)],
    ) {
        for (param, arg) in own.params.iter().zip(args) {
            if let Some(place) = self.parameter(own, *param) {
                self.give(arg, &Seen::bound(place, bound));
            }
        }
    }

    /// Calls the function value `called` with `args`, and puts its result in `to`.
    fn call_value(&mut self, called: &'mir Operand, args: &'mir [Operand], to: &Seen) {
        let value = self.operand(called);
        let Value::At(function) = &value else {
            self.leak_all(args);
            return self.found.give(Value::Unknown, to);
        };
        let Some(Type::Function(declared)) = self.found.places.kind_of(function) else {
            self.found.leak(&value);
            self.leak_all(args);
            return self.found.give(Value::Unknown, to);
        };
        for (position, arg) in args.iter().enumerate() {
            let rest = declared.rest.filter(|rest| *rest <= position);
            let Some(mut into) = self
                .found
                .places
                .part_of(function, rest.unwrap_or(position))
                .filter(|_| rest.is_some() || position < declared.params.len())
            else {
                self.leak(arg);
                continue;
            };
            // The rest is one list, or the call names its items.
            let is_list = crate::int_bools::operand_ty(self.mir, self.body, arg)
                .is_some_and(|ty| Some(&ty) == declared.params.get(rest.unwrap_or(position)));
            if rest.is_some()
                && !is_list
                && let Some(item) = self.found.places.part_of(&into, 0)
            {
                into = item;
            }
            self.give(arg, &into);
        }
        if let Some(gives) = self.found.places.part_of(function, declared.params.len()) {
            self.found.places.meet(Way::Given, &gives, to);
        }
    }

    /// Where the characters of `value`, which is made of its operands, come from.
    fn characters(&mut self, value: &'mir Rvalue) -> Value<'mir> {
        if Self::writes_plain_text(value) {
            return Value::Nothing;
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
            return self.written(operand);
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
            return Value::Any(vec![self.items(items), self.written(separator)]);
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
        Value::Unknown
    }

    /// What all of `operands` together are.
    fn all(&mut self, operands: impl IntoIterator<Item = &'mir Operand>) -> Value<'mir> {
        Value::Any(
            operands
                .into_iter()
                .map(|operand| self.written(operand))
                .collect(),
        )
    }

    /// What `operand` is when it is written as a text.
    fn written(&mut self, operand: &'mir Operand) -> Value<'mir> {
        let value = self.operand(operand);
        self.as_text(value)
    }

    /// `value` written as a text. What an object writes is its own affair.
    fn as_text(&mut self, value: Value<'mir>) -> Value<'mir> {
        match value {
            Value::At(seen) if !self.found.places.is_primitive(&seen) => Value::Unknown,
            Value::Any(several) => {
                Value::Any(several.into_iter().map(|one| self.as_text(one)).collect())
            }
            other @ (Value::At(_)
            | Value::Tested(..)
            | Value::Text(_)
            | Value::Nothing
            | Value::Unknown) => other,
        }
    }

    /// What the texts in the list `items` are made of.
    fn items(&mut self, items: &'mir Operand) -> Value<'mir> {
        if let Some(Rvalue::StringSplit { haystack, .. } | Rvalue::StringChars { haystack, .. }) =
            items.local().and_then(|local| self.temps.get(&local))
        {
            return self.written(haystack);
        }
        let Value::At(list) = self.operand(items) else {
            return Value::Unknown;
        };
        let item = self.found.places.part_of(&list, 0);
        self.as_text(item.map_or(Value::Unknown, Value::At))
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

/// What a constant is. One that UTF-8 cannot spell is only told by its characters.
fn of_constant(constant: &Constant, follow: Follow) -> Value<'_> {
    match constant {
        Constant::String(text) | Constant::Variant(_, text) => Value::Text(text),
        Constant::StringUnits(units)
            if follow == Follow::Characters && !units.contains(&u16::from(b'%')) =>
        {
            Value::Nothing
        }
        Constant::Bool(_)
        | Constant::Int(_)
        | Constant::Float(_)
        | Constant::BigInt(_)
        | Constant::PyInt(_)
        | Constant::Undefined
        | Constant::None => Value::Nothing,
        Constant::StringUnits(_) | Constant::Symbol(_) => Value::Unknown,
    }
}
