//! What the declarations of a program say of its places, whatever its bodies do: how a
//! module variable starts, which method answers for which, and what code outside can
//! put where.

use smelt_hir::literal_texts::{LiteralTexts, Notes as StatedTexts};
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{MethodSig, Symbol, Type, TypeId};

use super::{Definitions, Follow, of_constant};
use crate::places::{PlaceId, Seen, Slot, Way};
use crate::{
    BodyOwner, FuncId, HirOrigin, LocalId, LocalKind, Mir, MirClassProtocol, MirFunction,
    MirGlobalInit,
};

/// The notes of a program, by what they are of.
struct Notes<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// By the body and the declaration.
    stated: StatedTexts<'mir>,
}

impl<'mir> Notes<'mir> {
    /// Those of `mir`.
    fn of(mir: &'mir Mir) -> Self {
        Self {
            mir,
            stated: StatedTexts::of(&mir.literal_texts),
        }
    }

    /// That of what `function` returns, or its promise settles to.
    fn answer(&self, function: FuncId) -> Option<&'mir LiteralTexts> {
        self.mir.literal_answers.get(&function)
    }

    /// That of the parameter `local` of `function`.
    fn parameter(&self, function: &MirFunction, local: LocalId) -> Option<&'mir LiteralTexts> {
        self.stated.at(
            function.origin.body(),
            function.locals.get(local.index())?.span,
        )
    }
}

/// The part of `noted` at `position`.
fn part_note(noted: Option<&LiteralTexts>, position: usize) -> Option<&LiteralTexts> {
    let mut parts = noted?.inside.iter();
    parts
        .find(|(own, _)| *own == position)
        .map(|(_, part)| part)
}

impl<'mir> Definitions<'mir> {
    /// Adds what the declarations of `mir` define.
    pub(super) fn declare(&mut self, mir: &'mir Mir, follow: Follow) {
        for (global, index) in mir.globals.iter().zip(0..) {
            let place = self.places.slot(Slot::Global(index), global.ty).into();
            match &global.init {
                MirGlobalInit::Constant(constant) => {
                    self.give(of_constant(constant, follow), &place);
                }
                MirGlobalInit::Call(function) => {
                    if let Some(own) = mir.function(*function) {
                        let answer = Slot::Answer(BodyOwner::Function(*function));
                        let made = self.places.slot(answer, own.return_ty);
                        self.places.meet(Way::Given, &made.into(), &place);
                    }
                }
            }
        }
        self.inherit(mir);
        self.convert(mir);
        let notes = Notes::of(mir);
        self.state(mir, &notes);
        // Code outside calls what it can name, and makes objects of any record.
        for function in &mir.functions {
            if !mir.private_functions.contains(&function.id) {
                self.offer(mir, function, &notes);
            }
        }
        for (record, field) in fields(mir) {
            let place = self.places.slot(Slot::Field(record, field.name), field.ty);
            self.expose(mir, (place, field.ty), notes.stated.declared(field.span));
        }
    }

    /// Adds the unions that the declarations state.
    fn state(&mut self, mir: &'mir Mir, notes: &Notes<'mir>) {
        if notes.stated.is_empty() {
            return;
        }
        let functions = mir.functions.iter().map(|own| {
            let owner = BodyOwner::Function(own.id);
            (owner, own.origin.body(), &own.locals)
        });
        let closures = mir.closures.iter().map(|own| {
            let owner = BodyOwner::Closure(own.id);
            (owner, own.body, &own.locals)
        });
        for (owner, body, locals) in functions.chain(closures) {
            for (local, index) in locals.iter().zip(0..) {
                if local.kind != LocalKind::Temp
                    && let Some(noted) = notes.stated.at(body, local.span)
                {
                    let slot = Slot::Local(owner, LocalId(index));
                    let place = self.places.slot(slot, local.ty);
                    self.note(place, noted);
                }
            }
        }
        for function in &mir.functions {
            if let Some(noted) = notes.answer(function.id) {
                let place = self.answer_of(function);
                self.note(place, noted);
            }
        }
        for closure in &mir.closures {
            let noted = notes.stated.at(closure.body, closure.span);
            let answer = if closure.is_async {
                part_note(noted, 0)
            } else {
                noted
            };
            if let Some(own) = answer {
                let slot = Slot::Answer(BodyOwner::Closure(closure.id));
                let place = self.places.slot(slot, closure.return_ty);
                self.note(place, own);
            }
        }
        for (record, field) in fields(mir) {
            if let Some(noted) = notes.stated.declared(field.span) {
                let place = self.places.slot(Slot::Field(record, field.name), field.ty);
                self.note(place, noted);
            }
        }
        let of_classes = mir
            .classes
            .iter()
            .map(|own| (own.name, &own.abstract_methods));
        let of_interfaces = mir.interfaces.iter().map(|own| (own.name, &own.methods));
        for (record, methods) in of_classes.chain(of_interfaces) {
            for method in methods {
                let noted = notes.stated.declared(method.span);
                for (position, ty) in signature_types(method).enumerate() {
                    if let Some(own) = part_note(noted, position) {
                        let slot = Slot::Signature(record, method.name, position);
                        let place = self.places.slot(slot, ty);
                        self.note(place, own);
                    }
                }
            }
        }
    }

    /// `noted` is what the declaration of `place` states.
    fn note(&mut self, place: PlaceId, noted: &'mir LiteralTexts) {
        if let Some(union) = &noted.own
            && self.places.is_text(place)
        {
            self.declared.push((place, union));
        }
        for (position, inside) in &noted.inside {
            if let Some(part) = self.places.part(place, *position) {
                self.note(part, inside);
            }
        }
    }

    /// Relates what each class and interface declares to what it inherits.
    fn inherit(&mut self, mir: &'mir Mir) {
        for class in &mir.classes {
            for field in &class.fields {
                let own = self
                    .places
                    .slot(Slot::Field(class.name, field.name), field.ty);
                // A method that is a property too is that property.
                for method in &class.methods {
                    if mir.function(*method).and_then(method_name) == Some(field.name) {
                        self.places.meet_method(&own.into(), *method);
                    }
                }
            }
            for ancestor in mir.class_mro(class.name).into_iter().skip(1) {
                self.override_with(mir, class.name, ancestor);
            }
            for method in &class.abstract_methods {
                self.sign(mir, class.name, method);
            }
        }
        for interface in &mir.interfaces {
            for method in &interface.methods {
                self.sign(mir, interface.name, method);
            }
            for parent in &interface.extends {
                let mut given = Vec::new();
                for (position, ty) in parent.args.iter().enumerate() {
                    let slot = Slot::Heritage(interface.name, parent.parent, position);
                    given.push(self.places.slot(slot, *ty).into());
                }
                self.join_fields(interface.name, parent.parent, &given);
            }
        }
    }

    /// A property that `record` declares again is the one of `parent`, whose type
    /// arguments are `given`.
    fn join_fields(&mut self, record: Symbol, parent: Symbol, given: &[Seen]) {
        for name in self.places.record_fields(parent) {
            let declared = |owner| self.places.declared(owner, name);
            let (Some(own_ty), Some(other_ty)) = (declared(record), declared(parent)) else {
                continue;
            };
            let own = self.places.slot(Slot::Field(record, name), own_ty);
            let other = self.places.slot(Slot::Field(parent, name), other_ty);
            let shown = self.places.at(other, parent, given.to_vec());
            self.places.meet(Way::One, &own.into(), &shown);
        }
    }

    /// The methods and properties of `class` that `ancestor` has too are called and read
    /// through it.
    fn override_with(&mut self, mir: &'mir Mir, class: Symbol, ancestor: Symbol) {
        let given = self.places.inherited(class, ancestor);
        self.join_fields(class, ancestor, &given);
        let methods = |name| {
            mir.class_named(name)
                .into_iter()
                .flat_map(|own| &own.methods)
        };
        for own in methods(class).filter_map(|method| mir.function(*method)) {
            for other in methods(ancestor).filter_map(|method| mir.function(*method)) {
                if method_name(own).is_some() && method_name(own) == method_name(other) {
                    self.join_functions(own, other, ancestor, &given);
                }
            }
            let signatures = mir
                .class_named(ancestor)
                .into_iter()
                .flat_map(|found| &found.abstract_methods);
            for signature in signatures.filter(|sig| Some(sig.name) == method_name(own)) {
                for (position, ty) in signature_types(signature).enumerate() {
                    let slot = Slot::Signature(ancestor, signature.name, position);
                    let place = self.places.slot(slot, ty);
                    let shown = self.places.at(place, ancestor, given.clone());
                    let body = if position == signature.params.len() {
                        Some(self.answer_of(own))
                    } else {
                        // The first is the object.
                        self.parameter_of(own, position.saturating_add(1))
                    };
                    match body {
                        Some(runs) => self.places.meet(Way::One, &runs.into(), &shown),
                        None => self.places.open_seen(&shown),
                    }
                }
            }
        }
    }

    /// `own` runs where the program calls `other`, a method of `ancestor`, whose type
    /// arguments are `given`.
    fn join_functions(
        &mut self,
        own: &MirFunction,
        other: &MirFunction,
        ancestor: Symbol,
        given: &[Seen],
    ) {
        for position in 1..own.params.len().max(other.params.len()) {
            // One that is left out is `undefined`.
            if let (Some(place), Some(other_place)) = (
                self.parameter_of(own, position),
                self.parameter_of(other, position),
            ) {
                let shown = self.places.at(other_place, ancestor, given.to_vec());
                self.places.meet(Way::One, &place.into(), &shown);
            }
        }
        let (gives, other_gives) = (self.answer_of(own), self.answer_of(other));
        let shown = self.places.at(other_gives, ancestor, given.to_vec());
        if own.is_async == other.is_async {
            self.places.meet(Way::One, &gives.into(), &shown);
        } else {
            self.places.open(gives);
            self.places.open_seen(&shown);
        }
    }

    /// The place of the parameter of `function` at `position`.
    fn parameter_of(&mut self, function: &MirFunction, position: usize) -> Option<PlaceId> {
        let param = *function.params.get(position)?;
        let ty = function.locals.get(param.index())?.ty;
        let slot = Slot::Local(BodyOwner::Function(function.id), param);
        Some(self.places.slot(slot, ty))
    }

    /// The place of what `function` returns.
    fn answer_of(&mut self, function: &MirFunction) -> PlaceId {
        let slot = Slot::Answer(BodyOwner::Function(function.id));
        self.places.slot(slot, function.return_ty)
    }

    /// The method `signature` of `record`, which has no body, is the property of the
    /// same name that holds it.
    fn sign(&mut self, mir: &'mir Mir, record: Symbol, signature: &'mir MethodSig) {
        let property = self
            .places
            .declared(record, signature.name)
            .map(|ty| self.places.slot(Slot::Field(record, signature.name), ty));
        for (position, ty) in signature_types(signature).enumerate() {
            let slot = Slot::Signature(record, signature.name, position);
            let place = self.places.slot(slot, ty);
            let Some(function) = property else { continue };
            let is_method = matches!(
                self.places.kind(function),
                Some(Type::Function(held)) if held.params.len() == signature.params.len()
            );
            if is_method && let Some(own) = self.places.part(function, position) {
                // The property gives the promise, the signature what that settles to.
                let is_settled = matches!(self.places.kind(own), Some(Type::Future(_)))
                    && !matches!(mir.types.get(ty), Some(Type::Future(_)));
                let settled = if is_settled {
                    self.places.part(own, 0)
                } else {
                    None
                };
                self.places
                    .meet(Way::One, &place.into(), &settled.unwrap_or(own).into());
            } else {
                self.places.open(place);
                self.places.open(function);
            }
        }
    }

    /// Opens what the runtime calls or reads by itself: the methods of a protocol, and
    /// the two halves of a property.
    fn convert(&mut self, mir: &'mir Mir) {
        for class in &mir.classes {
            let halves = class
                .descriptors
                .iter()
                .flat_map(|own| [own.getter, own.setter]);
            let protocols = class.protocols.iter().flat_map(protocol_methods);
            for function in halves.flatten() {
                self.places.open_function(function);
            }
            for own in protocols
                .flatten()
                .filter_map(|method| mir.function(method))
            {
                // It runs on an object of the class, whose texts are what they are.
                for position in 1..own.params.len() {
                    if let Some(place) = self.parameter_of(own, position) {
                        self.places.open(place);
                    }
                }
                let answer = self.answer_of(own);
                self.places.open_answer(answer);
            }
        }
        let statics = mir.classes.iter().flat_map(|class| &class.static_fields);
        for inherited in statics.filter_map(|own| own.inherited.as_ref()) {
            self.places.open_function(inherited.getter);
            self.places.open_function(inherited.setter);
        }
        for (record, field) in &mir.accessor_fields {
            if let Some(ty) = self.places.declared(*record, *field) {
                let place = self.places.slot(Slot::Field(*record, *field), ty);
                self.places.open(place);
            }
        }
    }

    /// Code outside calls `function`, and keeps what that gives it.
    fn offer(&mut self, mir: &'mir Mir, function: &MirFunction, notes: &Notes<'mir>) {
        for (position, param) in function.params.iter().enumerate() {
            if let Some(place) = self.parameter_of(function, position)
                && let Some(local) = function.locals.get(param.index())
            {
                self.expose(mir, (place, local.ty), notes.parameter(function, *param));
            }
        }
        let answer = self.answer_of(function);
        // A text it is given is its own.
        if !self.places.holds_followed(answer) {
            let own = (answer, function.return_ty);
            self.expose(mir, own, notes.answer(function.id));
        }
    }

    /// Code outside puts values of the declared type in `place`, which `noted` is said
    /// of. The walk is over the type: a place can be a part of itself.
    fn expose(
        &mut self,
        mir: &'mir Mir,
        own: (PlaceId, TypeId),
        noted: Option<&'mir LiteralTexts>,
    ) {
        self.expose_within(mir, own, noted, &mut Vec::new());
    }

    /// [`Self::expose`] inside the unions `met`, each of which is part of itself: one in
    /// itself is the same place ([`crate::places::Places::part`]).
    fn expose_within(
        &mut self,
        mir: &'mir Mir,
        (place, ty): (PlaceId, TypeId),
        noted: Option<&'mir LiteralTexts>,
        met: &mut Vec<TypeId>,
    ) {
        if self.places.holds_followed(place) {
            self.outside
                .push((place, noted.and_then(|own| own.own.as_ref())));
        }
        let held = peel_optional(&mir.types, ty).0;
        if mir.types.is_part_of_itself(held) {
            if met.contains(&held) {
                return;
            }
            met.push(held);
        }
        let kind = mir.types.get(held);
        for (position, inside) in kind.into_iter().flat_map(Type::children).enumerate() {
            if let Some(part) = self.places.part(place, position) {
                self.expose_within(mir, (part, inside), part_note(noted, position), met);
            }
        }
    }
}

/// Every property a record of `mir` declares, with that record. One that is a method with
/// a body is declared there.
fn fields(mir: &Mir) -> impl Iterator<Item = (Symbol, &crate::MirField)> {
    let is_method = |record, name| {
        let class = mir.class_named(record).into_iter();
        let mut methods = class.flat_map(|own| &own.methods);
        methods.any(|method| mir.function(*method).and_then(method_name) == Some(name))
    };
    let of_interfaces = mir.interfaces.iter().map(|own| (own.name, &own.fields));
    let of_classes = mir.classes.iter().map(|own| (own.name, &own.fields));
    let records = of_interfaces.chain(of_classes);
    records
        .flat_map(|(record, own)| own.iter().map(move |field| (record, field)))
        .filter(move |(record, field)| !is_method(*record, field.name))
}

/// The types of a method without a body: its parameters, then what it returns.
fn signature_types(signature: &MethodSig) -> impl Iterator<Item = TypeId> + '_ {
    let params = signature.params.iter().map(|param| param.ty);
    params.chain([signature.return_ty])
}

/// The name of the method `function` is.
const fn method_name(function: &MirFunction) -> Option<Symbol> {
    match function.origin {
        HirOrigin::ClassMethod { method, .. } => Some(method),
        HirOrigin::Body(_)
        | HirOrigin::ClassConstructor { .. }
        | HirOrigin::ClassStaticMethod { .. } => None,
    }
}

/// The functions that `protocol` has the runtime call.
fn protocol_methods(protocol: &MirClassProtocol) -> Vec<Option<FuncId>> {
    match protocol {
        MirClassProtocol::Str { method } | MirClassProtocol::Repr { method } => vec![Some(*method)],
        MirClassProtocol::Eq { method, written } => vec![Some(*method), *written],
        MirClassProtocol::Hash { method } => vec![*method],
        MirClassProtocol::ObjectRepr { .. }
        | MirClassProtocol::PyEnum { .. }
        | MirClassProtocol::PyNamedTuple => Vec::new(),
        MirClassProtocol::PyTypedDict { as_dict, dynamic } => {
            let mut found = vec![Some(*as_dict)];
            found.extend(dynamic.iter().flat_map(|own| own.all().map(Some)));
            found
        }
        MirClassProtocol::PyException { args, context, .. } => vec![Some(*args), *context],
    }
}
