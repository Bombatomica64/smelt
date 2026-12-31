//! What an operation puts where, by the line the op table has for it
//! ([`smelt_hir::moves`]), or by hand for the forms that make, call or read a part of
//! something. One that is in neither may do anything with what it is given.

use smelt_hir::moves::Moved;
use smelt_hir::{AsyncOp, BinOp, Symbol, Type};

use super::{Follow, Reader, Value};
use crate::int_bools::declared_field;
use crate::lower::fields_set_before_a_read;
use crate::places::{Answer, Seen, Slot, Way};
use crate::stray_properties::PropertyKey;
use crate::{BodyOwner, LocalId, Operand, Rvalue};

/// What a line's letters stand for in one operation.
#[derive(Default)]
struct Letters<'mir> {
    /// For each letter, the places inside a container or a function that are of it.
    inside: Vec<(u8, Seen)>,
    /// The values that are given at one.
    given: Vec<(u8, Value<'mir>)>,
}

impl Letters<'_> {
    /// Whether anything stands at `letter`.
    fn has(&self, letter: u8) -> bool {
        let mut inside = self.inside.iter().map(|(own, _)| own);
        let mut given = self.given.iter().map(|(own, _)| own);
        inside.any(|own| *own == letter) || given.any(|own| *own == letter)
    }
}

impl<'mir> Reader<'_, 'mir> {
    /// Reads `value`, which is stored in `to`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation that is not here is read by its line in the op table"
    )]
    pub(super) fn value(&mut self, value: &'mir Rvalue, to: &Seen) {
        match value {
            // A cast leaves the value what it is: the types say how the two places meet.
            Rvalue::Use(operand)
            | Rvalue::StoreBack(operand)
            | Rvalue::UnknownCast { value: operand, .. } => self.give(operand, to),
            Rvalue::Await(future) => self.settled(future, to),
            Rvalue::GlobalGet { global } => {
                let read = self.global(*global).map_or(Value::Unknown, Value::At);
                self.found.give(read, to);
            }
            Rvalue::GlobalSet {
                global,
                value: stored,
            } => {
                if let Some(place) = self.global(*global) {
                    self.give(stored, &place);
                }
                self.give(stored, to);
            }
            Rvalue::GlobalTextPush { global, piece } => {
                let Some(place) = self.global(*global) else {
                    return;
                };
                let added = match self.follow {
                    Follow::Characters => self.operand(piece),
                    Follow::Whole => Value::Unknown,
                };
                self.found.give(added, &place);
            }
            Rvalue::List(items) | Rvalue::Set(items) => {
                let item = match self.found.places.kind_of(to) {
                    Some(Type::List(_) | Type::Set(_)) => self.found.places.part_of(to, 0),
                    _ => None,
                };
                for operand in items {
                    self.give_or_leak(operand, item.as_ref());
                }
                if item.is_none() {
                    self.found.give(Value::Unknown, to);
                }
            }
            Rvalue::Tuple(items) => {
                let is_tuple = matches!(self.found.places.kind_of(to), Some(Type::Tuple(slots)) if slots.len() == items.len());
                for (position, operand) in items.iter().enumerate() {
                    let item = if is_tuple {
                        self.found.places.part_of(to, position)
                    } else {
                        None
                    };
                    self.give_or_leak(operand, item.as_ref());
                }
                if !is_tuple {
                    self.found.give(Value::Unknown, to);
                }
            }
            Rvalue::Dict(entries) => self.fill(entries, to),
            Rvalue::Struct { class, fields } => {
                self.set(fields, to);
                for missing in self.unset(*class, fields) {
                    if let Some(property) = self.found.places.property(to, missing) {
                        self.found.places.open_seen(&property);
                    }
                }
            }
            Rvalue::RecordSpread {
                entries, copies, ..
            } => {
                self.set(entries, to);
                for (field, source) in copies {
                    let copied = self.part(source, PropertyKey::Field(*field));
                    if let Some(property) = self.found.places.property(to, *field) {
                        self.found.give(copied, &property);
                    } else {
                        self.found.leak(&copied);
                    }
                }
            }
            Rvalue::DictAssign {
                target, sources, ..
            } => self.merge(target, sources, to),
            Rvalue::DictEntryPush { entry, item, .. } => {
                let list = match self.operand(entry) {
                    Value::At(list) => self.found.places.part_of(&list, 0),
                    _ => None,
                };
                self.give_or_leak(item, list.as_ref());
            }
            Rvalue::Closure { id, captures } => self.closure(*id, captures, to),
            Rvalue::ClosureCall { callee, args } => self.call_value(callee, args, to),
            Rvalue::GeneratorYield {
                value: yielded,
                delegate,
                ..
            } => {
                let steps = self.answer().map(|(answer, _)| answer);
                let part = |reader: &mut Self, position| {
                    let own = steps.as_ref()?;
                    let is_steps = matches!(
                        reader.found.places.kind_of(own),
                        Some(Type::Generator { .. })
                    );
                    if is_steps {
                        reader.found.places.part_of(own, position)
                    } else {
                        None
                    }
                };
                let gives = part(self, 0);
                self.give_or_leak(yielded, gives.as_ref());
                let sent = part(self, 2).map_or(Value::Unknown, Value::At);
                self.found.give(sent, to);
                // A step of the other generator is one of this.
                if let Some(other) = delegate {
                    self.leak(other);
                    if let Some(own) = &steps {
                        self.found.places.open_seen(own);
                    }
                }
            }
            // Without a receiver they are `undefined`, which is no text.
            Rvalue::OptionalField { receiver, field } => {
                let read = self.part(receiver, PropertyKey::Field(*field));
                self.found.give(read, to);
            }
            Rvalue::OptionalIndex {
                receiver, index, ..
            } => {
                if let Value::At(object) = self.operand(receiver) {
                    self.key(index, &object);
                }
                let read = self.part(receiver, PropertyKey::of_index(index));
                self.found.give(read, to);
            }
            Rvalue::TupleIndex { tuple, index } => {
                let read = match self.operand(tuple) {
                    Value::At(seen)
                        if matches!(self.found.places.kind_of(&seen), Some(Type::Tuple(_))) =>
                    {
                        self.found.places.part_of(&seen, *index)
                    }
                    other => {
                        self.found.leak(&other);
                        None
                    }
                };
                self.found.give(read.map_or(Value::Unknown, Value::At), to);
            }
            Rvalue::AsyncOp { op, args } => self.promise(*op, args, to),
            // `+` puts the items of two lists of Python in a third.
            Rvalue::Binary { lhs, rhs, .. }
                if !self
                    .found
                    .places
                    .holds_no_text(self.found.places.place_of(to))
                    && !self.found.places.kind_of(to).is_some_and(Type::is_text) =>
            {
                self.give(lhs, to);
                self.give(rhs, to);
            }
            Rvalue::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::Lt | BinOp::Lte | BinOp::Gt | BinOp::Gte) {
                    self.order(lhs, rhs);
                }
                self.made(value, to);
            }
            Rvalue::Unary { .. } => self.made(value, to),
            // The methods of the bound run on what is none of its objects.
            Rvalue::BoundMethod { bound, .. } | Rvalue::BoundField { bound, .. } => {
                self.found.places.open_record(*bound);
                value.reads(|operand| self.leak(operand));
                self.found.give(Value::Unknown, to);
            }
            // Any class that extends this one can be the one it is run on.
            Rvalue::StaticDispatch { class, .. } => {
                self.open_statics(*class);
                value.reads(|operand| self.leak(operand));
                self.found.give(Value::Unknown, to);
            }
            Rvalue::ClassValue {
                class,
                constructor: None,
            } => {
                self.open_statics(*class);
                self.found.give(Value::Unknown, to);
            }
            _ => {
                if !self.by_line(value, to) {
                    value.reads(|operand| self.leak(operand));
                    self.made(value, to);
                }
            }
        }
    }

    /// What `key` names in the object `operand`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn part(&mut self, operand: &'mir Operand, key: PropertyKey<'_>) -> Value<'mir> {
        let own = match self.operand(operand) {
            Value::At(object)
                if self
                    .found
                    .places
                    .kind_of(&object)
                    .is_some_and(Type::is_text) =>
            {
                return if self.follow == Follow::Characters {
                    Value::At(object)
                } else {
                    Value::Unknown
                };
            }
            Value::At(object) => self.parts_at(&object, key),
            _ => None,
        };
        own.map_or(Value::Unknown, |all| {
            Value::Any(all.into_iter().map(Value::At).collect())
        })
    }

    /// Two containers that are put in order are of one type in Rust, so what is in them
    /// is too.
    fn order(&mut self, lhs: &'mir Operand, rhs: &'mir Operand) {
        let (Value::At(left), Value::At(right)) = (self.operand(lhs), self.operand(rhs)) else {
            return;
        };
        let places = &mut self.found.places;
        let is_container =
            |seen: &Seen| matches!(places.kind_of(seen), Some(Type::List(_) | Type::Tuple(_)));
        if is_container(&left) && is_container(&right) {
            places.meet(Way::One, &left, &right);
        }
    }

    /// Opens what the constructor and the static methods of `class` take and give, and
    /// those of each class that extends it.
    fn open_statics(&mut self, class: Symbol) {
        for own in &self.mir.classes {
            if self.mir.class_mro(own.name).contains(&class) {
                for function in own.constructor.iter().chain(&own.static_methods) {
                    self.found.places.open_function(*function);
                }
            }
        }
    }

    /// `to` is given what the operation `value` makes of its operands.
    fn made(&mut self, value: &'mir Rvalue, to: &Seen) {
        let made = match self.follow {
            Follow::Characters => self.characters(value),
            Follow::Whole => Value::Unknown,
        };
        self.found.give(made, to);
    }

    /// Puts `operand` in `to`, or where nobody follows it.
    fn give_or_leak(&mut self, operand: &'mir Operand, to: Option<&Seen>) {
        match to {
            Some(place) => self.give(operand, place),
            None => self.leak(operand),
        }
    }

    /// Whether an object of a record may be in `to`.
    pub(super) fn holds_record(&mut self, to: &Seen) -> bool {
        match self.found.places.kind_of(to) {
            Some(Type::Class { .. }) => true,
            Some(Type::Union(arms)) => (0..arms.len()).any(|position| {
                let arm = self.found.places.part_of(to, position);
                arm.is_some_and(|own| self.holds_record(&own))
            }),
            _ => false,
        }
    }

    /// Puts the entries of a literal in the object or dictionary `to`.
    pub(super) fn fill(&mut self, entries: &'mir [(Operand, Operand)], to: &Seen) {
        match self.found.places.kind_of(to) {
            Some(Type::Union(arms)) => {
                for position in 0..arms.len() {
                    if let Some(arm) = self.found.places.part_of(to, position)
                        && matches!(
                            self.found.places.kind_of(&arm),
                            Some(
                                Type::Class { .. }
                                    | Type::Dict(..)
                                    | Type::JsMap(..)
                                    | Type::Unknown
                            )
                        )
                    {
                        self.fill(entries, &arm);
                    }
                }
            }
            Some(Type::Dict(..) | Type::JsMap(..)) => {
                let (keys, values) = (
                    self.found.places.part_of(to, 0),
                    self.found.places.part_of(to, 1),
                );
                for (key, held) in entries {
                    self.give_or_leak(key, keys.as_ref());
                    self.give_or_leak(held, values.as_ref());
                }
            }
            Some(Type::Class { .. }) => {
                for (key, held) in entries {
                    let named = PropertyKey::of_index(key);
                    let property = self.parts_at(to, named).and_then(|mut own| own.pop());
                    if property.is_none() && matches!(named, PropertyKey::Computed) {
                        self.found.places.open_seen(to);
                    }
                    self.give_or_leak(held, property.as_ref());
                }
            }
            _ => {
                for (_, held) in entries {
                    self.leak(held);
                }
                self.found.places.open_seen(to);
            }
        }
    }

    /// Puts `entries` in the properties of the object `to`.
    fn set(&mut self, entries: &'mir [(Symbol, Operand)], to: &Seen) {
        for (field, value) in entries {
            let property = self
                .parts_at(to, PropertyKey::Field(*field))
                .and_then(|mut own| own.pop());
            self.give_or_leak(value, property.as_ref());
        }
    }

    /// The properties that an object of `class` can be seen without, when it is made with
    /// `entries`. One that may be left out is `undefined` there, which is no text; any
    /// other shows what is made up for it.
    ///
    /// A constructor stores the rest after it makes the object, before anything sees
    /// it, and the constructor of the class it extends answers for what it inherits.
    fn unset(&self, class: Symbol, entries: &[(Symbol, Operand)]) -> Vec<Symbol> {
        let function = match self.body.owner {
            BodyOwner::Function(id) => self.mir.function(id),
            BodyOwner::Closure(_) => None,
        };
        let settled = function
            .and_then(|constructor| fields_set_before_a_read(self.mir, constructor))
            .filter(|(own, _)| *own == class)
            .map(|(_, stored)| stored);
        let own = self.mir.class_named(class).map(|found| &found.fields);
        let is_own = |name| own.is_some_and(|all| all.iter().any(|field| field.name == name));
        // A method that another class overrides is a property here as well, which every
        // object has. An abstract one is answered by the class that extends this one.
        let is_abstract = self
            .mir
            .class_named(class)
            .is_some_and(|found| found.is_abstract);
        let is_method = |name| {
            self.found.places.method_of(class, name).is_some()
                || is_abstract
                    && declared_field(self.mir, class, name).is_some_and(|field| {
                        matches!(self.mir.types.get(field.ty), Some(Type::Function(_)))
                    })
        };
        let is_optional = |name| {
            declared_field(self.mir, class, name).is_some_and(|field| {
                matches!(self.mir.types.get(field.ty), Some(Type::Optional(..)))
            })
        };
        let mut missing = self.found.places.record_fields(class);
        missing.retain(|name| {
            let is_given = entries.iter().any(|(given, _)| given == name);
            let is_stored = settled
                .as_ref()
                .is_some_and(|stored| stored.contains(name) || !is_own(*name));
            !is_given && !is_stored && !is_optional(*name) && !is_method(*name)
        });
        missing
    }

    /// Copies the entries of `sources` to `target`, which is what `to` is given.
    fn merge(&mut self, target: &'mir Operand, sources: &'mir [Operand], to: &Seen) {
        self.give(target, to);
        let into = self.operand(target);
        for source in sources {
            let given = self.operand(source);
            match (&into, &given) {
                (Value::At(object), Value::At(other))
                    if matches!(self.found.places.kind_of(object), Some(Type::Dict(..)))
                        && matches!(self.found.places.kind_of(other), Some(Type::Dict(..))) =>
                {
                    self.found.places.meet(Way::One, other, object);
                }
                (Value::At(object), _) => {
                    self.found.places.open_seen(object);
                    self.share(&given);
                }
                _ => self.share(&given),
            }
        }
    }

    /// Hands what the properties of `object` hold to something that may do anything with
    /// it, but not the object: a text among them stays what it is.
    fn share(&mut self, object: &Value<'mir>) {
        let Value::At(seen) = object else {
            return self.found.leak(object);
        };
        let Some(Type::Class { name, .. }) = self.found.places.kind_of(seen) else {
            return self.found.leak(object);
        };
        for field in self.found.places.record_fields(*name) {
            if let Some(property) = self.found.places.property(seen, field) {
                self.found.leak(&Value::At(property));
            }
        }
    }

    /// The closure `id`, made with `captures`, is the function value in `to`. A captured
    /// variable is the variable itself.
    fn closure(&mut self, id: crate::ClosureId, captures: &'mir [Operand], to: &Seen) {
        let Some(closure) = self.mir.closure(id) else {
            return;
        };
        let owner = BodyOwner::Closure(id);
        for (capture, operand) in closure.captures.iter().zip(captures) {
            let Some(local) = capture.target_local else {
                continue;
            };
            let Some(decl) = closure.locals.get(local.index()) else {
                continue;
            };
            let inside = self.found.places.slot(Slot::Local(owner, local), decl.ty);
            let around = operand.local().and_then(|own: LocalId| self.local(own));
            match around {
                Some(own) => self.found.places.meet(Way::One, &own, &inside.into()),
                None => self.found.places.open(inside),
            }
        }
        self.found.places.meet_body(
            to,
            closure.as_mir_body(),
            Answer {
                ty: closure.return_ty,
                is_async: closure.is_async,
                skipped: 0,
            },
            None,
        );
    }

    /// Reads the operation `op` on promises.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation that is not here may do anything with what it is given"
    )]
    fn promise(&mut self, op: AsyncOp, args: &'mir [Operand], to: &Seen) {
        let is_promise = matches!(self.found.places.kind_of(to), Some(Type::Future(_)));
        let settles = if is_promise {
            self.found.places.part_of(to, 0)
        } else {
            None
        };
        match (op, args, settles) {
            (AsyncOp::Resolve, [_, value], Some(held)) => self.settled(value, &held),
            (AsyncOp::Resolve, [_], _)
            | (AsyncOp::Sleep | AsyncOp::PySleep | AsyncOp::ExitDrain, ..) => {}
            (AsyncOp::SpawnLocal | AsyncOp::CreateTask | AsyncOp::PyRun, [promise], _)
            | (AsyncOp::WaitFor, [promise, _], _) => self.give(promise, to),
            (AsyncOp::Finally, [promise, callback], _) => {
                self.give(promise, to);
                self.leak(callback);
            }
            (AsyncOp::Race | AsyncOp::Any, _, Some(held)) => {
                for arg in args {
                    self.awaited(arg, &held);
                }
            }
            (AsyncOp::All | AsyncOp::PyGather, _, Some(held)) => {
                let is_tuple = matches!(self.found.places.kind_of(&held), Some(Type::Tuple(_)));
                for (position, arg) in args.iter().enumerate() {
                    match self
                        .found
                        .places
                        .part_of(&held, if is_tuple { position } else { 0 })
                    {
                        Some(item) => self.awaited(arg, &item),
                        None => self.leak(arg),
                    }
                }
            }
            (AsyncOp::Then | AsyncOp::Catch, [promise, callback], Some(held)) => {
                self.continued(op, promise, callback, &held);
            }
            (AsyncOp::Promise, [executor], Some(held)) => {
                let value = self.operand(executor);
                let resolve = match &value {
                    Value::At(own) => self.found.places.part_of(own, 0),
                    _ => None,
                };
                if let Some(called) = resolve
                    && matches!(self.found.places.kind_of(&called), Some(Type::Function(_)))
                {
                    // One that takes nothing resolves to nothing.
                    if let Some(given) = self.found.places.part_of(&called, 0) {
                        self.found.places.meet(Way::One, &given, &held);
                    }
                } else {
                    self.found.leak(&value);
                    self.found.places.open_seen(&held);
                }
            }
            _ => {
                self.leak_all(args);
                self.found.give(Value::Unknown, to);
            }
        }
    }

    /// What `promises`, one or a list of them, settle to is what `held` holds.
    fn awaited(&mut self, promises: &'mir Operand, held: &Seen) {
        let value = self.operand(promises);
        let mut own = if let Value::At(own) = &value {
            Some(own.clone())
        } else {
            None
        };
        if let Some(list) = own.clone()
            && matches!(self.found.places.kind_of(&list), Some(Type::List(_)))
        {
            own = self.found.places.part_of(&list, 0);
        }
        own = own.filter(|one| matches!(self.found.places.kind_of(one), Some(Type::Future(_))));
        if let Some(settled) = own.and_then(|one| self.found.places.part_of(&one, 0)) {
            self.found.places.meet(Way::One, &settled, held);
        } else {
            self.found.leak(&value);
            self.found.places.open_seen(held);
        }
    }

    /// `callback` runs when `promise` settles, and what it answers goes to `held`.
    fn continued(
        &mut self,
        op: AsyncOp,
        promise: &'mir Operand,
        callback: &'mir Operand,
        held: &Seen,
    ) {
        let (waited, called_next) = (self.operand(promise), self.operand(callback));
        if let (Value::At(own), Value::At(next)) = (&waited, &called_next)
            && matches!(self.found.places.kind_of(own), Some(Type::Future(_)))
            && let Some(Type::Function(called)) = self.found.places.kind_of(next)
            && let Some(value) = self.found.places.part_of(own, 0)
            && let Some(mut gives) = self.found.places.part_of(next, called.params.len())
        {
            if op == AsyncOp::Catch {
                self.found.places.meet(Way::One, &value, held);
            }
            if !called.params.is_empty()
                && let Some(takes) = self.found.places.part_of(next, 0)
            {
                if op == AsyncOp::Catch {
                    // What was thrown may be anything.
                    self.found.places.open_seen(&takes);
                } else {
                    self.found.places.meet(Way::One, &value, &takes);
                }
            }
            if matches!(self.found.places.kind_of(&gives), Some(Type::Future(_)))
                && let Some(settled) = self.found.places.part_of(&gives, 0)
            {
                gives = settled;
            }
            self.found.places.meet(Way::One, &gives, held);
        } else {
            self.found.leak(&waited);
            self.found.leak(&called_next);
            self.found.places.open_seen(held);
        }
    }

    /// Reads `value` by its line in the op table, if it has one.
    fn by_line(&mut self, value: &'mir Rvalue, to: &Seen) -> bool {
        let Some((operands, gives)) = value.moved() else {
            return false;
        };
        let mut letters = Letters::default();
        let mut is_known = true;
        let mut values = Vec::new();
        for (operand, moved) in operands {
            let given = self.operand(operand);
            is_known &= self.spell(&given, moved, &mut letters);
            values.push(given);
        }
        if is_known {
            self.join(letters, gives, to, value);
        } else {
            for given in &values {
                self.found.leak(given);
            }
            self.made(value, to);
        }
        true
    }

    /// Notes what stands at each letter of `moved` in `value`. Answers whether the value
    /// is what the line says.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn spell(&mut self, value: &Value<'mir>, moved: Moved, letters: &mut Letters<'mir>) -> bool {
        match moved {
            Moved::Read => true,
            Moved::Is(letter) => {
                letters.given.push((letter, value.clone()));
                true
            }
            Moved::SeenOf(parts) => {
                let mut own = Letters::default();
                if self.spell(value, Moved::Of(parts), &mut own) {
                    letters.inside.append(&mut own.inside);
                }
                true
            }
            Moved::Of(_) | Moved::Each(_) | Moved::Function(..) => match value {
                Value::At(seen) => self.spell_inside(seen, moved, letters),
                _ => matches!(value, Value::Nothing),
            },
        }
    }

    /// Notes the places at each letter of `moved` in `seen`, inside something. Answers
    /// whether it is what the line says.
    fn spell_inside(&mut self, seen: &Seen, moved: Moved, letters: &mut Letters<'mir>) -> bool {
        let Some(kind) = self.found.places.kind_of(seen) else {
            return false;
        };
        let count = kind.children().count();
        let mut part = |reader: &mut Self, position, own| {
            let inside = reader.found.places.part_of(seen, position);
            inside.is_some_and(|place| reader.spell_inside(&place, own, letters))
        };
        match moved {
            Moved::Read => true,
            Moved::Is(letter) => {
                letters.inside.push((letter, seen.clone()));
                true
            }
            Moved::Of(parts) | Moved::SeenOf(parts) => {
                let is_container = matches!(
                    kind,
                    Type::List(_)
                        | Type::Set(_)
                        | Type::Dict(..)
                        | Type::JsMap(..)
                        | Type::Tuple(_)
                        | Type::Generator { .. }
                        | Type::GeneratorResult { .. }
                );
                is_container
                    && count == parts.len()
                    && parts
                        .iter()
                        .enumerate()
                        .all(|(position, own)| part(self, position, *own))
            }
            Moved::Each(own) => {
                matches!(kind, Type::Tuple(_))
                    && (0..count).all(|position| part(self, position, *own))
            }
            Moved::Function(takes, gives) => {
                let Type::Function(function) = kind else {
                    return false;
                };
                let known = function.params.len().min(takes.len());
                function.params.len() <= takes.len()
                    && takes
                        .iter()
                        .take(known)
                        .enumerate()
                        .all(|(position, own)| part(self, position, *own))
                    && part(self, function.params.len(), *gives)
            }
        }
    }

    /// Relates all that stands at one letter, and gives `to` what `gives` says.
    fn join(&mut self, mut letters: Letters<'mir>, gives: Moved, to: &Seen, value: &'mir Rvalue) {
        match gives {
            Moved::Read => self.made(value, to),
            Moved::Is(_) => {}
            Moved::Of(_) | Moved::SeenOf(_) | Moved::Each(_) | Moved::Function(..) => {
                let mut made = Letters::default();
                // Something else than the container, a `None` say, is not of the letters.
                if !self.spell_inside(to, gives, &mut made) {
                    self.found.give(Value::Unknown, to);
                }
                for (letter, place) in &made.inside {
                    // Nobody said what is there.
                    if !letters.has(*letter) {
                        self.found.places.open_seen(place);
                    }
                }
                letters.inside.append(&mut made.inside);
            }
        }
        let Letters { inside, given } = letters;
        for (letter, place) in &inside {
            // One that stands for all of the letter.
            if let Some((_, first)) = inside.iter().find(|(own, _)| own == letter) {
                self.found.places.meet(Way::One, place, first);
            }
        }
        for (letter, held) in &given {
            if let Some((_, first)) = inside.iter().find(|(own, _)| own == letter) {
                self.found.give(held.clone(), first);
            }
        }
        if let Moved::Is(letter) = gives {
            let mut read = Vec::new();
            if let Some((_, first)) = inside.iter().find(|(own, _)| *own == letter) {
                read.push(Value::At(first.clone()));
            } else {
                read.extend(
                    given
                        .into_iter()
                        .filter(|(own, _)| *own == letter)
                        .map(|(_, held)| held),
                );
            }
            let all = if read.is_empty() {
                Value::Unknown
            } else {
                Value::Any(read)
            };
            self.found.give(all, to);
        }
    }
}
