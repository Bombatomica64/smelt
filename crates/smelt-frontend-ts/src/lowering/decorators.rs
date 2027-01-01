//! Decorators of a class and its members, called where the class is evaluated,
//! and `accessor` fields.
//!
//! A decorator is a function: it gets the method and says what stands in its
//! place. So the class
//!
//! ```ts
//! class Counter { @times(3) run(step: number): number { return step; } }
//! ```
//!
//! is written, before it is lowered, as the class that calls it:
//!
//! ```ts
//! class Counter {
//!   static #decorator_0 = times(3);
//!   static #decorated_run = Counter.#decorator_0(
//!     function run(this: Counter, step: number): number { return this.#undecorated_run(step); },
//!     { kind: "method", name: "run", .. });
//!   run(step: number): number { return Counter.#decorated_run.call(this, step); }
//!   #undecorated_run(step: number): number { return step; }
//! }
//! ```
//!
//! What the decorator does then happens in the program, in the order ECMA-262
//! gives (`ClassDefinitionEvaluation`): the decorator expressions as they stand,
//! then their calls, those of static methods first and of one method from the
//! last to the first, those of fields after all others, then the static fields
//! and blocks. A decorator the checker says returns nothing needs no slot: the
//! method stays a direct call.
//!
//! A getter and a setter are decorated as a method is. The decorator of a field
//! answers a function its first value goes through:
//!
//! ```ts
//! class Form { @trimmed name = " a "; }
//! // is
//! class Form {
//!   static #begun_name_0 = trimmed(undefined, { kind: "field", name: "name", .. });
//!   name = Form.#begun_name_0.call(this, " a ");
//! }
//! ```
//!
//! `accessor x = 1` is a private field, a getter and a setter
//! ([`DecoratedClasses::accessor`]), decorated or not. Its decorator is handed
//! the two functions and answers any of `get`, `set` and `init`.
//!
//! A decorator of the class itself is called here when it returns nothing or the
//! class it got. What another returns takes the place of the class
//! ([`crate::replaced_classes`]); the run at build time does that where its function
//! is not known ([`smelt_specialize::calls_decorators_in_place`]):
//!
//! ```ts
//! @sealed class Point { static origin = zero(); }
//! // is
//! class Point {
//!   static #added_to_class = [];
//!   static { sealed(Point, { kind: "class", name: "Point", .. }); }
//!   static origin = zero();
//!   static { for (const run of Point.#added_to_class) run.call(Point); }
//! }
//! ```
//!
//! The slot has the method's own type
//! ([`ModuleBuilder::decorated_slot_types`]), so a call through it is typed
//! whatever types the decorator declares.
//!
//! The added nodes stand after the end of the file, where the checker says
//! nothing, except the decorator's call: it takes the place of the decorator
//! (`@times(3)`), which is where the checker says what it resolved to.

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn, TakeIn, Vec as ArenaVec};
use oxc::ast::ast::{
    AccessorProperty, AccessorPropertyType, BindingPattern, CallExpression, Class, ClassElement,
    Decorator, Expression, FormalParameters, MethodDefinition, MethodDefinitionKind,
    PrivateIdentifier, Program, PropertyDefinition, PropertyKey, Statement, TSTypeAnnotation,
};
use oxc::ast_visit::{VisitMut, walk_mut};
use oxc::parser::Parser;
use oxc::span::{GetSpan, SourceType, Span};
use smelt_hir::{ErasureReason, FunctionType, Type, TypeId};
use smelt_ts_model::{TsType, TsTypeFacts, TsTypeKind};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use super::{ModuleBuilder, SmeltError};
use crate::context::AddInitializer;

/// What the name of a method's own body starts with.
const UNDECORATED: &str = "undecorated_";
/// What the name of the slot holding a decorated method starts with.
const DECORATED: &str = "decorated_";
/// What the name of the slot holding what a field's first value goes through
/// starts with.
const BEGUN: &str = "begun_";
/// What the name of the slot holding the getter of an `accessor` starts with.
const READ: &str = "read_";
/// What the name of the slot holding the setter of an `accessor` starts with.
const WRITTEN: &str = "written_";
/// What the name of the static holding a decorator, or what it answers for an
/// `accessor`, starts with.
const HELD: &str = "decorator_";
/// What the name of the field an `accessor` keeps its value in starts with.
const STORED: &str = "accessor_";
/// The name of the list of what the decorators of the class itself add.
const ADDED: &str = "added_to_class";
/// What the text calls a class whose name it cannot say.
const CLASS: &str = "$class";
/// What a private name of the class itself starts with in the text. Any other in
/// it is one of this module's.
const DECLARED: &str = "declared_";

/// A class whose written text is no class, and what the parser says of it.
pub(in crate::lowering) type Unwritten = (Span, String);

/// Write the decorated classes of `program`, the module `source` at `path`, as
/// classes that call their decorators ([module docs](self)). `initializers`
/// says whether the program names `addInitializer`, and `same` where the class
/// decorators start that answer the class they got. Answers those that could not
/// be written, which would lose their members: a text that does not parse is an
/// error of this module's.
pub(in crate::lowering) fn call_decorators<'a>(
    program: &mut Program<'a>,
    allocator: &'a Allocator,
    (source, path): (&str, &str),
    facts: Option<&TsTypeFacts>,
    initializers: AddInitializer,
    same: Option<&HashSet<u32>>,
) -> Vec<Unwritten> {
    if !source.contains('@') && !source.contains("accessor") {
        return Vec::new();
    }
    let mut classes = DecoratedClasses {
        allocator,
        path,
        facts,
        initializers,
        same,
        free: u32::try_from(source.len()).unwrap_or(u32::MAX),
        unwritten: Vec::new(),
    };
    classes.visit_program(program);
    classes.unwritten
}

/// The visitor behind [`call_decorators`].
struct DecoratedClasses<'s, 'a> {
    /// The module's arena.
    allocator: &'a Allocator,
    /// The module's path.
    path: &'s str,
    /// What the checker says of the program.
    facts: Option<&'s TsTypeFacts>,
    /// Whether a decorator can add an initializer.
    initializers: AddInitializer,
    /// Where the class decorators start that answer the class they got.
    same: Option<&'s HashSet<u32>>,
    /// The first place after the file no added node stands at.
    free: u32,
    /// The classes that could not be written.
    unwritten: Vec<Unwritten>,
}

/// What a decorator can return.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Returned {
    /// Nothing.
    Nothing,
    /// A function.
    Function,
    /// Either, as far as its type says.
    Either,
}

/// The nodes of the class that stand in what is written about it as text, by
/// the name each has there.
#[derive(Default)]
struct Holes<'a> {
    /// Expressions (`$e0`).
    expressions: Vec<Expression<'a>>,
    /// Parameter lists (`$p0`).
    parameters: Vec<FormalParameters<'a>>,
    /// Return types (`$r0`).
    returns: Vec<ArenaBox<'a, TSTypeAnnotation<'a>>>,
    /// The place in the source each static named after one of these has its type
    /// from: the decorator `#decorator_N` holds, the field of `#begun_x`.
    typed: HashMap<String, Span>,
    /// The places of the decorators whose calls are written `$cN(..)`.
    calls: Vec<Span>,
    /// What functions are called (`$f0`). A method can be named what no function
    /// can (`delete`, `#run`, `get size`).
    functions: Vec<String>,
}

/// What becomes of a member whose place others take.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Own {
    /// It is renamed, and follows the one that stands for it.
    Renamed,
    /// It starts with the value of the first member written for it.
    Begun,
    /// It is gone.
    Replaced,
}

/// The members written for one of the class.
struct Standing {
    /// The place of that one in the class.
    position: usize,
    /// How many are written for it.
    members: usize,
    /// What becomes of it.
    own: Own,
}

/// The text of what a class gets, and the nodes in it.
#[derive(Default)]
struct Written<'a> {
    /// The static members, in the order they run.
    statics: String,
    /// Members in the place of the class's own, one after the other.
    standing: Vec<Standing>,
    /// Their text.
    members: String,
    /// The nodes of the class in both.
    holes: Holes<'a>,
}

impl<'a> Written<'a> {
    /// The text that stands for `expression`.
    fn expression(&mut self, expression: Expression<'a>) -> String {
        let hole = self.holes.expressions.len();
        self.holes.expressions.push(expression);
        format!("$e{hole}")
    }

    /// The text of the type annotation `annotation`, if there is one.
    fn annotation(
        &mut self,
        annotation: Option<&TSTypeAnnotation<'a>>,
        at: &'a Allocator,
    ) -> String {
        annotation.map_or_default(|annotation| {
            let hole = self.holes.returns.len();
            self.holes
                .returns
                .push(ArenaBox::new_in(annotation.clone_in(at), &at));
            format!(": $r{hole}")
        })
    }

    /// The text that names a function `called`, nothing where it has no name.
    fn function_name(&mut self, called: Option<String>) -> String {
        called.map_or_default(|called| {
            let hole = self.holes.functions.len();
            self.holes.functions.push(called);
            format!("$f{hole}")
        })
    }

    /// The text of the call of `callee`, the decorator at `span`.
    fn call(&mut self, span: Span, callee: &str, value: &str, context: &str) -> String {
        let hole = self.holes.calls.len();
        self.holes.calls.push(span);
        format!("$c{hole}({callee}, {value}, {context})")
    }
}

/// A class being written.
struct Subject<'c> {
    /// What its own code calls it.
    name: &'c str,
    /// The type of its instances.
    instance: &'c str,
}

impl<'c> Subject<'c> {
    /// The type an instance has for the initializers a decorator adds. They run
    /// before its fields are set, when one of a generic class is no `C<any>`.
    fn made(&self) -> &'c str {
        if self.instance == self.name {
            self.instance
        } else {
            "any"
        }
    }
}

/// A decorated member, or an `accessor`.
struct Member<'c, 'a> {
    /// Its place in the class.
    position: usize,
    /// The member.
    element: &'c ClassElement<'a>,
    /// Its decorators.
    decorators: &'c [Decorator<'a>],
    /// Whether the class has it, and not its instances.
    is_static: bool,
}

impl<'c, 'a> Member<'c, 'a> {
    /// The member `element` at `position`, when it is one this module writes.
    fn of(position: usize, element: &'c ClassElement<'a>) -> Option<Self> {
        let (decorators, is_static) = match element {
            ClassElement::MethodDefinition(method) => (&method.decorators, method.r#static),
            ClassElement::PropertyDefinition(field) => (&field.decorators, field.r#static),
            ClassElement::AccessorProperty(accessor)
                if accessor.r#type == AccessorPropertyType::AccessorProperty =>
            {
                return Some(Self {
                    position,
                    element,
                    decorators: &accessor.decorators,
                    is_static: accessor.r#static,
                });
            }
            _ => return None,
        };
        (!decorators.is_empty()).then_some(Self {
            position,
            element,
            decorators,
            is_static,
        })
    }

    /// Whether it is a field, whose decorators run after those of all others.
    const fn is_field(&self) -> bool {
        matches!(self.element, ClassElement::PropertyDefinition(_))
    }

    /// The type of what has the member, `subject`'s class or its instances.
    const fn owner<'n>(&self, subject: &Subject<'n>) -> &'n str {
        if self.is_static {
            "any"
        } else {
            subject.instance
        }
    }

    /// What the member is of, in the code of the class.
    const fn holder<'n>(&self, subject: &Subject<'n>) -> &'n str {
        if self.is_static { subject.name } else { "this" }
    }

    /// What a declaration of it starts with.
    const fn place(&self) -> &'static str {
        if self.is_static { "static " } else { "" }
    }
}

impl<'a> VisitMut<'a> for DecoratedClasses<'_, 'a> {
    /// A class without a name that has decorators is left to the build: in its
    /// methods nothing written here could name it. `this` stands for one that has
    /// only an undecorated `accessor`, whose own functions are all that say it.
    fn visit_class(&mut self, class: &mut Class<'a>) {
        walk_mut::walk_class(self, class);
        let in_place = smelt_specialize::calls_decorators_in_place(class, &|decorator| {
            self.returned(decorator.span) == Returned::Nothing
                || (self.same).is_some_and(|same| same.contains(&decorator.span.start))
        });
        let members = || class.body.body.iter().enumerate();
        let written = !class.decorators.is_empty()
            || members().any(|(position, element)| Member::of(position, element).is_some());
        // A class run while the program is built is written there.
        if written && (in_place || !smelt_specialize::has_decorators(class)) {
            let name = match &class.id {
                // No text can say the name of one that another takes the place of
                // (`crate::replaced_classes`).
                Some(id) if id.name.contains('#') => CLASS.to_owned(),
                Some(id) => id.name.to_string(),
                None => "this".to_owned(),
            };
            self.rewrite(class, &name);
        }
    }
}

impl<'a> DecoratedClasses<'_, 'a> {
    /// Write the class `name` as one that calls its decorators and has no
    /// `accessor`.
    fn rewrite(&mut self, class: &mut Class<'a>, name: &str) {
        let arguments = class.type_parameters.as_ref().map_or_default(|declared| {
            format!("<{}>", vec!["any"; declared.params.len()].join(", "))
        });
        let subject = Subject {
            name,
            instance: &format!("{name}{arguments}"),
        };
        let mut written = Written::default();
        let members: Vec<_> = (class.body.body.iter().enumerate())
            .filter_map(|(position, element)| Member::of(position, element))
            .collect();
        let decorates = |is_static: bool| {
            self.initializers == AddInitializer::Named
                && members.iter().any(|member| {
                    member.is_static == is_static
                        && matches!(member.element, ClassElement::MethodDefinition(_))
                })
        };
        let (of_class, of_instances) = (decorates(true), decorates(false));
        for (declared, owner, list) in [
            (of_class, format!("typeof {name}"), "initializers_of_class"),
            (of_instances, subject.made().to_owned(), "initializers"),
        ] {
            if declared {
                let _ = write!(
                    written.statics,
                    "static #{list}: ((this: {owner}) => void)[] = [];"
                );
            }
        }
        let callees_of_class = self.decorator_values(&class.decorators, name, &mut written);
        let callees: Vec<_> = members
            .iter()
            .map(|member| self.decorator_values(member.decorators, name, &mut written))
            .collect();
        for (fields, is_static) in [(false, true), (false, false), (true, true), (true, false)] {
            for (member, own) in members.iter().zip(&callees) {
                if (member.is_field(), member.is_static) == (fields, is_static) {
                    self.write(member, &subject, own, &mut written);
                }
            }
        }
        let after = self.decorate_class(class, name, &callees_of_class, &mut written);
        if of_class {
            let _ = write!(
                written.statics,
                "static {{ for (const run of {name}.#initializers_of_class) run.call({name}); }}"
            );
        }
        let adds = self.initializers == AddInitializer::Named
            && members
                .iter()
                .any(|member| !member.is_static && !member.decorators.is_empty());
        if adds {
            let instance = subject.made();
            let _ = write!(
                written.statics,
                "static #initialize(made: {instance}, added: ((this: {instance}) => void)[]): void \
                 {{ for (const run of added) run.call(made); }}"
            );
        }
        let made = if of_instances {
            initialized(name, "initialized", "initializers")
        } else {
            String::new()
        };
        self.splice(class, written, &made, &after);
        class.decorators = ArenaVec::new_in(&self.allocator);
    }

    /// Write the calls of the decorators of `class` itself, which `callees` name
    /// and which return nothing, and answer the member that ends the class: it runs
    /// what they added, once the static fields have their values.
    fn decorate_class(
        &self,
        class: &Class<'a>,
        name: &str,
        callees: &[String],
        written: &mut Written<'a>,
    ) -> String {
        if callees.is_empty() {
            return String::new();
        }
        let adds = self.initializers == AddInitializer::Named;
        let added = if adds {
            let _ = write!(
                written.statics,
                "static #{ADDED}: ((this: typeof {name}) => void)[] = [];"
            );
            format!("{name}.#{ADDED}.push(added);")
        } else {
            String::new()
        };
        let context = format!(
            "{{ kind: \"class\", name: {name:?}, metadata: undefined as any, \
             addInitializer(added: (this: typeof {name}) => void) {{ {added} }} }}"
        );
        for (decorator, callee) in class.decorators.iter().zip(callees).rev() {
            let called = written.call(decorator.span, callee, name, &context);
            let _ = write!(written.statics, "static {{ {called}; }}");
        }
        if adds {
            format!("static {{ for (const run of {name}.#{ADDED}) run.call({name}); }}")
        } else {
            String::new()
        }
    }

    /// What each of `decorators`, all of one member or of the class, is called by.
    /// One that is no name is evaluated, and kept in a static of its own, before any is called.
    fn decorator_values(
        &self,
        decorators: &[Decorator<'a>],
        name: &str,
        written: &mut Written<'a>,
    ) -> Vec<String> {
        decorators
            .iter()
            .map(|decorator| {
                let value = written.expression(decorator.expression.clone_in(self.allocator));
                if matches!(decorator.expression, Expression::Identifier(_)) {
                    return value;
                }
                let held = format!("{HELD}{}", written.holes.typed.len());
                written
                    .holes
                    .typed
                    .insert(held.clone(), decorator.expression.span());
                let _ = write!(written.statics, "static #{held} = {value};");
                format!("{name}.#{held}")
            })
            .collect()
    }

    /// Write the calls of the decorators of `member`, which `callees` name, and
    /// what takes its place.
    fn write(
        &self,
        member: &Member<'_, 'a>,
        subject: &Subject<'_>,
        callees: &[String],
        written: &mut Written<'a>,
    ) {
        match member.element {
            ClassElement::MethodDefinition(method) => {
                self.decorate(member, method, subject, callees, written);
            }
            ClassElement::PropertyDefinition(field) => {
                let key = self.key(member, &field.key, "", written);
                let slots = self.begin(
                    member,
                    &key,
                    "field",
                    field.key.span(),
                    (subject, callees),
                    written,
                );
                let value = self.first_value(field.value.as_ref(), written);
                let begun = through(&slots, subject.name, value);
                let _ = write!(
                    written.members,
                    "{}{} = {begun};",
                    member.place(),
                    key.declared
                );
                let added = self.run_added(member, &key, subject, written);
                written.standing.push(Standing {
                    position: member.position,
                    members: added.saturating_add(1),
                    own: Own::Begun,
                });
            }
            ClassElement::AccessorProperty(accessor) => {
                self.accessor(member, accessor, subject, callees, written);
            }
            _ => {}
        }
    }

    /// How `key` of `member` is written. `kind` tells a getter's name from its
    /// setter's.
    fn key(
        &self,
        member: &Member<'_, 'a>,
        key: &PropertyKey<'a>,
        kind: &str,
        written: &mut Written<'a>,
    ) -> MemberKey {
        let start = member.element.span().start;
        let named = MemberKey::of(key, start, kind, written.holes.expressions.len());
        if named.declared.starts_with('[')
            && let Some(computed) = key.as_expression()
        {
            written.expression(computed.clone_in(self.allocator));
        }
        named
    }

    /// The first value of a field, `undefined` where it has none.
    fn first_value(&self, value: Option<&Expression<'a>>, written: &mut Written<'a>) -> String {
        value.map_or_else(
            || "undefined as any".to_owned(),
            |value| written.expression(value.clone_in(self.allocator)),
        )
    }

    /// Write the calls of the decorators of the field `key`, and answer the
    /// slots its first value goes through, in order. `typed` is where the
    /// checker says the field's type.
    fn begin(
        &self,
        member: &Member<'_, 'a>,
        key: &MemberKey,
        kind: &str,
        typed: Span,
        (subject, callees): (&Subject<'_>, &[String]),
        written: &mut Written<'a>,
    ) -> Vec<String> {
        let plain = &key.plain;
        let owner = member.owner(subject);
        self.list_added(member, key, subject, written);
        let mut slots = Vec::new();
        for (place, (decorator, callee)) in member.decorators.iter().zip(callees).enumerate().rev()
        {
            let context = self.context(key, member, subject, kind);
            let called = written.call(decorator.span, callee, "undefined", &context);
            let answer = self.returned(decorator.span);
            if answer == Returned::Nothing {
                let _ = write!(written.statics, "static {{ {called}; }}");
                continue;
            }
            let slot = format!("{BEGUN}{plain}_{place}");
            written.holes.typed.insert(slot.clone(), typed);
            let other = if answer == Returned::Function {
                String::new()
            } else {
                format!(" ?? {}", same(owner))
            };
            let _ = write!(written.statics, "static #{slot} = {called}{other};");
            slots.push(slot);
        }
        slots.reverse();
        slots
    }

    /// Write `accessor x: T = v` as the field that keeps the value and the
    /// getter and the setter of it, and the calls of its decorators.
    fn accessor(
        &self,
        member: &Member<'_, 'a>,
        accessor: &AccessorProperty<'a>,
        subject: &Subject<'_>,
        callees: &[String],
        written: &mut Written<'a>,
    ) {
        let key = self.key(member, &accessor.key, "", written);
        let typed = accessor.key.span();
        let annotation = written.annotation(accessor.type_annotation.as_deref(), self.allocator);
        let (plain, declared, place) = (&key.plain, &key.declared, member.place());
        let (name, owner, holder) = (subject.name, member.owner(subject), member.holder(subject));
        let stored = format!("{STORED}{plain}");
        let mut read = None;
        let mut write = None;
        let mut slots = Vec::new();
        if !callees.is_empty() {
            self.list_added(member, &key, subject, written);
            let own = member.decorators.len();
            for (slot, function) in [
                (
                    format!("{READ}{plain}_{own}"),
                    format!(
                        "function (this: {owner}){annotation} {{ return {holder}.#{stored}; }}"
                    ),
                ),
                (
                    format!("{WRITTEN}{plain}_{own}"),
                    format!(
                        "function (this: {owner}, value{annotation}): void \
                         {{ {holder}.#{stored} = value; }}"
                    ),
                ),
            ] {
                let _ = write!(written.statics, "static #{slot} = {function};");
                written.holes.typed.insert(slot, typed);
            }
            let mut reader = format!("{READ}{plain}_{own}");
            let mut writer = format!("{WRITTEN}{plain}_{own}");
            for (position, (decorator, callee)) in
                member.decorators.iter().zip(callees).enumerate().rev()
            {
                let context = self.context(&key, member, subject, "accessor");
                let functions = format!("{{ get: {name}.#{reader}, set: {name}.#{writer} }}");
                let called = written.call(decorator.span, callee, &functions, &context);
                if self.returned(decorator.span) == Returned::Nothing {
                    let _ = write!(written.statics, "static {{ {called}; }}");
                    continue;
                }
                let answered = format!("{HELD}{plain}_{position}");
                let _ = write!(written.statics, "static #{answered} = {called};");
                written.holes.typed.insert(answered.clone(), decorator.span);
                let mut answer = |slot: &str, asked: &str, other: &str| {
                    if !self.can_answer(decorator.span, asked) {
                        return None;
                    }
                    let slot = format!("{slot}{plain}_{position}");
                    let _ = write!(
                        written.statics,
                        "static #{slot} = {name}.#{answered}?.{asked} ?? {other};"
                    );
                    written.holes.typed.insert(slot.clone(), typed);
                    Some(slot)
                };
                if let Some(slot) = answer(READ, "get", &format!("{name}.#{reader}")) {
                    reader.clone_from(&slot);
                    read = Some(slot);
                }
                if let Some(slot) = answer(WRITTEN, "set", &format!("{name}.#{writer}")) {
                    writer.clone_from(&slot);
                    write = Some(slot);
                }
                slots.extend(answer(BEGUN, "init", &same(owner)));
            }
            slots.reverse();
        }
        let value = self.first_value(accessor.value.as_ref(), written);
        let begun = through(&slots, name, value);
        let reads = read.map_or_else(
            || format!("{holder}.#{stored}"),
            |slot| format!("{name}.#{slot}.call(this)"),
        );
        let writes = write.map_or_else(
            || format!("{holder}.#{stored} = value"),
            |slot| format!("{name}.#{slot}.call(this, value)"),
        );
        written.holes.typed.insert(stored.clone(), typed);
        let _ = write!(written.members, "{place}#{stored}{annotation} = {begun};");
        let added = self.run_added(member, &key, subject, written);
        let _ = write!(
            written.members,
            "{place}get {declared}(){annotation} {{ return {reads}; }} \
             {place}set {declared}(value{annotation}) {{ {writes}; }}"
        );
        written.standing.push(Standing {
            position: member.position,
            members: added.saturating_add(3),
            own: Own::Replaced,
        });
    }

    /// Declare the list of what the decorators of the field `key` add.
    fn list_added(
        &self,
        member: &Member<'_, 'a>,
        key: &MemberKey,
        subject: &Subject<'_>,
        written: &mut Written<'a>,
    ) {
        if self.initializers == AddInitializer::Named {
            let _ = write!(
                written.statics,
                "static #initializers_of_{}: ((this: {}) => void)[] = [];",
                key.plain,
                if member.is_static {
                    "any"
                } else {
                    subject.made()
                }
            );
        }
    }

    /// Write the member that runs what the decorators of the field `key` added,
    /// once the field has its value, and answer how many that takes.
    fn run_added(
        &self,
        member: &Member<'_, 'a>,
        key: &MemberKey,
        subject: &Subject<'_>,
        written: &mut Written<'a>,
    ) -> usize {
        if self.initializers == AddInitializer::Unnamed || member.decorators.is_empty() {
            return 0;
        }
        let (name, plain) = (subject.name, &key.plain);
        let list = format!("initializers_of_{plain}");
        if member.is_static {
            let _ = write!(
                written.members,
                "static {{ for (const run of {name}.#{list}) run.call({name}); }}"
            );
        } else {
            written
                .members
                .push_str(&initialized(name, &format!("initialized_{plain}"), &list));
        }
        1
    }

    /// Write the calls of the decorators of `method`, a method, a getter or a
    /// setter, which `callees` name, and the one that takes its place.
    fn decorate(
        &self,
        member: &Member<'_, 'a>,
        method: &MethodDefinition<'a>,
        subject: &Subject<'_>,
        callees: &[String],
        written: &mut Written<'a>,
    ) {
        let name = subject.name;
        let (word, kind) = match method.kind {
            MethodDefinitionKind::Get => ("get ", "getter"),
            MethodDefinitionKind::Set => ("set ", "setter"),
            _ => ("", "method"),
        };
        let key = self.key(member, &method.key, word, written);
        let (parameters, passed) = self.forwarded(&method.value.params, name);
        let hole = written.holes.parameters.len();
        written.holes.parameters.push(parameters);
        let returned = written.annotation(method.value.return_type.as_deref(), self.allocator);
        let plain = &key.plain;
        let holder = member.holder(subject);
        // An accessor is one still, so that its uses are typed as one.
        let own = match method.kind {
            MethodDefinitionKind::Get => format!("return {holder}.#{UNDECORATED}{plain}"),
            MethodDefinitionKind::Set => format!("{holder}.#{UNDECORATED}{plain} = {passed}"),
            _ => format!("return {holder}.#{UNDECORATED}{plain}({passed})"),
        };
        // In the function its own name would hide that of the class.
        let shown = key.called.as_ref().map(|text| format!("{word}{text}"));
        let own_name = written.function_name(shown.filter(|text| text != name));
        let owner = member.owner(subject);
        let mut value =
            format!("function {own_name}(this: {owner}, $p{hole}){returned} {{ {own}; }}");
        let mut kept = 0_usize;
        let mut replaced = false;
        // Whether `value` is a slot, which can be named twice.
        let mut is_held = false;
        for (decorator, callee) in method.decorators.iter().zip(callees).rev() {
            let context = self.context(&key, member, subject, kind);
            let answer = self.returned(decorator.span);
            if answer != Returned::Function && !is_held {
                let _ = write!(
                    written.statics,
                    "static #{DECORATED}{plain}_{kept} = {value};"
                );
                value = format!("{name}.#{DECORATED}{plain}_{kept}");
                kept = kept.saturating_add(1);
                is_held = true;
            }
            let called = written.call(decorator.span, callee, &value, &context);
            match answer {
                Returned::Nothing => {
                    let _ = write!(written.statics, "static {{ {called}; }}");
                }
                Returned::Function => value = called,
                Returned::Either => value = format!("({called} ?? {value})"),
            }
            is_held &= answer == Returned::Nothing;
            replaced |= answer != Returned::Nothing;
        }
        let forwarded = if replaced {
            let _ = write!(written.statics, "static #{DECORATED}{plain} = {value};");
            let passed = if passed.is_empty() {
                "this".to_owned()
            } else {
                format!("this, {passed}")
            };
            let answer = if method.kind == MethodDefinitionKind::Set {
                ""
            } else {
                "return "
            };
            format!("{answer}{name}.#{DECORATED}{plain}.call({passed})")
        } else {
            own
        };
        let taken = if method.kind == MethodDefinitionKind::Get {
            String::new()
        } else {
            format!("$p{hole}")
        };
        let _ = write!(
            written.members,
            "{}{word}{}({taken}){returned} {{ {forwarded}; }}",
            member.place(),
            key.declared
        );
        written.standing.push(Standing {
            position: member.position,
            members: 1,
            own: Own::Renamed,
        });
    }

    /// The context object a decorator of `member`, a `kind` named `key`, gets.
    fn context(
        &self,
        key: &MemberKey,
        member: &Member<'_, 'a>,
        subject: &Subject<'_>,
        kind: &str,
    ) -> String {
        let MemberKey {
            name: shown,
            read,
            private,
            ..
        } = key;
        let has = key.tested();
        let (name, owner, is_static) = (subject.name, member.owner(subject), member.is_static);
        let added = if self.initializers == AddInitializer::Unnamed {
            String::new()
        } else if matches!(kind, "field" | "accessor") {
            format!("{name}.#initializers_of_{}.push(added);", key.plain)
        } else if is_static {
            format!("{name}.#initializers_of_class.push(added);")
        } else {
            format!("{name}.#initializers.push(added);")
        };
        // Any object can be asked whether it has the member.
        let asked = if *private { owner } else { "any" };
        let made = if is_static { "any" } else { subject.made() };
        let mut access = format!("has: (of: {asked}) => {has} in of");
        if kind != "setter" {
            let _ = write!(access, ", get: (of: {owner}) => of{read}");
        }
        if !matches!(kind, "method" | "getter") {
            let _ = write!(
                access,
                ", set: (of: {owner}, value) => {{ of{read} = value; }}"
            );
        }
        format!(
            "{{ kind: \"{kind}\", name: {shown}, static: {is_static}, private: {private}, \
             access: {{ {access} }}, metadata: undefined as any, \
             addInitializer(added: (this: {made}) => void) {{ {added} }} }}"
        )
    }

    /// What the decorator at `span` returns.
    fn returned(&self, span: Span) -> Returned {
        let answered = self
            .facts
            .and_then(|facts| facts.type_at(self.path, span.start, span.end));
        if answered.is_some_and(TsType::is_nothing) {
            return Returned::Nothing;
        }
        match answered.map(|ty| &ty.kind) {
            Some(TsTypeKind::Object(object)) if !object.call_signatures.is_empty() => {
                Returned::Function
            }
            _ => Returned::Either,
        }
    }

    /// Whether what the decorator at `span` returns can have the member `name`.
    fn can_answer(&self, span: Span, name: &str) -> bool {
        let answered = self
            .facts
            .and_then(|facts| facts.type_at(self.path, span.start, span.end));
        match answered.map(|ty| &ty.kind) {
            Some(TsTypeKind::Object(object)) => object
                .properties
                .iter()
                .any(|property| property.name == name),
            _ => true,
        }
    }

    /// The parameters of a function that hands `parameters` on, and the
    /// arguments it passes. `taken` is a name none of them may have.
    ///
    /// A default stays with the method: the decorator's function sees the
    /// argument that is missing.
    fn forwarded(
        &self,
        parameters: &FormalParameters<'a>,
        taken: &str,
    ) -> (FormalParameters<'a>, String) {
        let mut handed = parameters.clone_in(self.allocator);
        let mut passed = Vec::new();
        for (position, parameter) in handed.items.iter_mut().enumerate() {
            let name = self.named(&mut parameter.pattern, position, taken);
            parameter.accessibility = None;
            if parameter.initializer.take().is_some() {
                parameter.optional = true;
            }
            passed.push(name);
        }
        if let Some(rest) = &mut handed.rest {
            let name = self.named(&mut rest.rest.argument, handed.items.len(), taken);
            passed.push(format!("...{name}"));
        }
        (handed, passed.join(", "))
    }

    /// The name `pattern` binds, once it binds one.
    fn named(&self, pattern: &mut BindingPattern<'a>, position: usize, taken: &str) -> String {
        if let BindingPattern::BindingIdentifier(id) = &*pattern
            && id.name != taken
        {
            return id.name.to_string();
        }
        let name = format!("argument_{position}");
        let builder = oxc::ast::builder::AstBuilder::new(self.allocator);
        *pattern = BindingPattern::BindingIdentifier(ArenaBox::new_in(
            oxc::ast::ast::BindingIdentifier::new(
                pattern.span(),
                self.allocator.alloc_str(&name),
                &builder,
            ),
            &self.allocator,
        ));
        name
    }

    /// Put what is `written` into `class`: the statics first, then `made`, and
    /// each written member where the one it stands for is, and `after` at the end.
    fn splice(&mut self, class: &mut Class<'a>, written: Written<'a>, made: &str, after: &str) {
        let text = format!(
            "class Written {{ {}{made}{}{after} }}",
            written.statics, written.members
        );
        let kept = self.allocator.alloc_str(&text);
        let parsed = Parser::new(
            self.allocator,
            kept,
            SourceType::default().with_typescript(true),
        )
        .parse();
        let said = format!("{:?}", parsed.diagnostics);
        let is_whole = parsed.diagnostics.is_empty();
        let mut program = parsed.program;
        let Some(Statement::ClassDeclaration(parsed_class)) =
            program.body.first_mut().filter(|_| is_whole)
        else {
            self.unwritten.push((
                class.span,
                format!("the class that calls its decorators does not parse: {said} in {text}"),
            ));
            return;
        };
        let mut placed = Placed {
            allocator: self.allocator,
            after: self.free,
            class: class.span.start,
            name: class.id.as_ref().map(|id| id.name.as_str()),
            holes: written.holes,
        };
        placed.visit_class(parsed_class);
        self.free = self
            .free
            .saturating_add(u32::try_from(text.len()).unwrap_or(u32::MAX));
        let own = class.body.body.take_in(&self.allocator);
        let mut body = ArenaVec::new_in(&self.allocator);
        let added = parsed_class.body.body.take_in(&self.allocator);
        let standing: usize = written.standing.iter().map(|place| place.members).sum();
        let mut members: Vec<_> = added.into_iter().collect();
        let last = (!after.is_empty()).then(|| members.pop()).flatten();
        let of_members = members.split_off(members.len().saturating_sub(standing));
        body.extend(members);
        // By the place they stand in: how, and the members.
        let mut of_members = of_members.into_iter();
        let mut by_position: HashMap<usize, (Own, Vec<ClassElement<'a>>)> = written
            .standing
            .iter()
            .map(|place| {
                let taken = of_members.by_ref().take(place.members).collect();
                (place.position, (place.own, taken))
            })
            .collect();
        for (position, mut element) in own.into_iter().enumerate() {
            let Some((becomes, mut taken)) = by_position.remove(&position) else {
                body.push(element);
                continue;
            };
            match (&mut element, becomes) {
                (ClassElement::MethodDefinition(method), Own::Renamed) => {
                    if let Some(ClassElement::MethodDefinition(replaced)) = taken.first_mut() {
                        replaced.accessibility = method.accessibility;
                        replaced.r#override = method.r#override;
                        // The checker says a getter's type at its name.
                        if let PropertyKey::StaticIdentifier(name) = &mut replaced.key {
                            name.span = method.key.span();
                        }
                    }
                    self.undecorate(method, class.span.start);
                    body.extend(taken);
                    body.push(element);
                }
                (ClassElement::PropertyDefinition(field), Own::Begun) => {
                    let mut taken = taken.into_iter();
                    if let Some(ClassElement::PropertyDefinition(mut begun)) = taken.next() {
                        field.value = begun.value.take();
                    }
                    field.decorators = ArenaVec::new_in(&self.allocator);
                    body.push(element);
                    body.extend(taken);
                }
                (ClassElement::AccessorProperty(accessor), _) => {
                    for replaced in &mut taken {
                        if let ClassElement::MethodDefinition(replaced) = replaced {
                            replaced.accessibility = accessor.accessibility;
                            replaced.r#override = accessor.r#override;
                            if let PropertyKey::StaticIdentifier(name) = &mut replaced.key {
                                name.span = accessor.key.span();
                            }
                            for parameter in &mut replaced.value.params.items {
                                if let BindingPattern::BindingIdentifier(id) =
                                    &mut parameter.pattern
                                {
                                    id.span = accessor.key.span();
                                }
                            }
                        }
                    }
                    body.extend(taken);
                }
                _ => body.push(element),
            }
        }
        body.extend(last);
        class.body.body = body;
    }

    /// Make `method`, of the class at `start`, the private one its decorators
    /// are handed.
    fn undecorate(&self, method: &mut MethodDefinition<'a>, start: u32) {
        let kind = match method.kind {
            MethodDefinitionKind::Get => "get ",
            MethodDefinitionKind::Set => "set ",
            _ => "",
        };
        let plain = MemberKey::of(&method.key, method.span.start, kind, 0).plain;
        method.decorators = ArenaVec::new_in(&self.allocator);
        method.accessibility = None;
        method.r#override = false;
        method.computed = false;
        let builder = oxc::ast::builder::AstBuilder::new(self.allocator);
        let name = self
            .allocator
            .alloc_str(&of_class(&format!("{UNDECORATED}{plain}"), start));
        method.key = PropertyKey::PrivateIdentifier(ArenaBox::new_in(
            PrivateIdentifier::new(method.key.span(), name, &builder),
            &self.allocator,
        ));
    }
}

/// The private name `name` of the class at `start`, which no class that extends
/// it or that it extends has.
fn of_class(name: &str, start: u32) -> String {
    smelt_hir::shared_private_name(name, usize::try_from(start).unwrap_or_default())
}

/// The function that answers what it is given, for a decorator that answers none.
fn same(owner: &str) -> String {
    format!("function (this: {owner}, value) {{ return value; }}")
}

/// `value` handed through each of `slots` of the class `name`.
fn through(slots: &[String], name: &str, value: String) -> String {
    slots.iter().fold(value, |value, slot| {
        format!("{name}.#{slot}.call(this, {value})")
    })
}

/// The field `field` that runs what is in the `list` of the class `name` when an
/// instance is made.
fn initialized(name: &str, field: &str, list: &str) -> String {
    format!("#{field}: void = {name}.#initialize(this, {name}.#{list});")
}

/// How a member is named.
struct MemberKey {
    /// The name in letters a private name may have.
    plain: String,
    /// The key as the class declares it.
    declared: String,
    /// The name the context gives, as an expression.
    name: String,
    /// The member read of it.
    read: String,
    /// The `name` of its function, where the program says it.
    called: Option<String>,
    /// Whether it is a private name.
    private: bool,
}

impl MemberKey {
    /// The key `key` of the member at `start`; a computed one is the expression
    /// `$e` and `hole`. `kind` is `get ` or `set ` for one of such a pair.
    ///
    /// The expression stands in the class, in the context and in `access`, so it is
    /// evaluated more than once. It is a literal or the name of a constant
    /// (`[Symbol.iterator]`, `[KEY]`): a key that runs code is refused where the
    /// member is lowered.
    fn of(key: &PropertyKey<'_>, start: u32, kind: &str, hole: usize) -> Self {
        let kind = kind.replace(' ', "_");
        if let PropertyKey::PrivateIdentifier(id) = key {
            let spelled = format!("#{DECLARED}{}", id.name);
            return Self {
                plain: format!("{kind}{}", id.name),
                name: format!("\"#{}\"", id.name),
                read: format!(".{spelled}"),
                declared: spelled,
                called: Some(format!("#{}", id.name)),
                private: true,
            };
        }
        let name = key
            .static_name()
            .and_then(oxc::ast::StaticPropertyName::into_cow_str);
        let called = name.as_deref().map(str::to_owned);
        match name {
            Some(name) if is_name(&name) => Self {
                plain: format!("{kind}{name}"),
                name: format!("\"{name}\""),
                read: format!(".{name}"),
                called,
                declared: name.into_owned(),
                private: false,
            },
            _ => Self {
                plain: format!("{kind}at_{start}"),
                name: format!("$e{hole}"),
                read: format!("[$e{hole}]"),
                declared: format!("[$e{hole}]"),
                called,
                private: false,
            },
        }
    }

    /// What `in` tests for the member with.
    fn tested(&self) -> &str {
        if self.private {
            &self.declared
        } else {
            &self.name
        }
    }
}

/// Whether `text` can be written as a name.
fn is_name(text: &str) -> bool {
    let mut letters = text.chars();
    letters
        .next()
        .is_some_and(|first| first == '_' || first == '$' || first.is_alphabetic())
        && letters.all(|letter| letter == '_' || letter == '$' || letter.is_alphanumeric())
}

/// Puts what was parsed from text at its place, with the class's own nodes in
/// it.
struct Placed<'a> {
    /// The module's arena.
    allocator: &'a Allocator,
    /// The place of the text.
    after: u32,
    /// The start of the class.
    class: u32,
    /// The name of the class.
    name: Option<&'a str>,
    /// The class's nodes.
    holes: Holes<'a>,
}

impl Placed<'_> {
    /// The number of the hole `name` when it is one of `kind`.
    fn hole(name: &str, kind: &str) -> Option<usize> {
        name.strip_prefix(kind)?.parse().ok()
    }
}

impl<'a> VisitMut<'a> for Placed<'a> {
    fn visit_span(&mut self, span: &mut Span) {
        *span = Span::new(
            span.start.saturating_add(self.after),
            span.end.saturating_add(self.after),
        );
    }

    fn visit_identifier_reference(
        &mut self,
        identifier: &mut oxc::ast::ast::IdentifierReference<'a>,
    ) {
        walk_mut::walk_identifier_reference(self, identifier);
        if let Some(name) = self.name.filter(|_| identifier.name == CLASS) {
            identifier.name = name.into();
        }
    }

    fn visit_private_identifier(&mut self, identifier: &mut PrivateIdentifier<'a>) {
        self.visit_span(&mut identifier.span);
        let name = identifier.name.as_str();
        let name = name
            .strip_prefix(DECLARED)
            .map_or_else(|| of_class(name, self.class), str::to_owned);
        identifier.name = self.allocator.alloc_str(&name).into();
    }

    /// The checker says what type a static has where what it holds is written.
    fn visit_property_definition(&mut self, property: &mut PropertyDefinition<'a>) {
        let typed = (property.key.private_name())
            .and_then(|name| self.holes.typed.get(name.as_str()))
            .copied();
        walk_mut::walk_property_definition(self, property);
        if let Some(span) = typed
            && let PropertyKey::PrivateIdentifier(id) = &mut property.key
        {
            id.span = span;
        }
    }

    fn visit_function(
        &mut self,
        function: &mut oxc::ast::ast::Function<'a>,
        flags: oxc::syntax::scope::ScopeFlags,
    ) {
        walk_mut::walk_function(self, function, flags);
        if let Some(id) = &mut function.id
            && let Some(called) =
                Self::hole(&id.name, "$f").and_then(|hole| self.holes.functions.get(hole))
        {
            id.name = self.allocator.alloc_str(called).into();
        }
    }

    fn visit_formal_parameters(&mut self, parameters: &mut FormalParameters<'a>) {
        walk_mut::walk_formal_parameters(self, parameters);
        let hole = parameters
            .items
            .first()
            .and_then(|parameter| parameter.pattern.get_identifier_name())
            .and_then(|name| Self::hole(&name, "$p"));
        if let Some(handed) = hole.and_then(|hole| self.holes.parameters.get(hole)) {
            *parameters = handed.clone_in(self.allocator);
        }
    }

    fn visit_ts_type_annotation(&mut self, annotation: &mut TSTypeAnnotation<'a>) {
        walk_mut::walk_ts_type_annotation(self, annotation);
        if let oxc::ast::ast::TSType::TSTypeReference(reference) = &annotation.type_annotation
            && let oxc::ast::ast::TSTypeName::IdentifierReference(id) = &reference.type_name
            && let Some(returned) =
                Self::hole(&id.name, "$r").and_then(|hole| self.holes.returns.get(hole))
        {
            annotation.type_annotation = returned.type_annotation.clone_in(self.allocator);
        }
    }

    fn visit_call_expression(&mut self, call: &mut CallExpression<'a>) {
        walk_mut::walk_call_expression(self, call);
        if let Expression::Identifier(id) = &call.callee
            && let Some(span) =
                Self::hole(&id.name, "$c").and_then(|hole| self.holes.calls.get(hole))
        {
            call.span = *span;
            let mut arguments = call.arguments.take_in(&self.allocator).into_iter();
            if let Some(callee) = arguments.next().map(Expression::try_from)
                && let Ok(callee) = callee
            {
                call.callee = callee;
            }
            call.arguments.extend(arguments);
        }
    }

    fn visit_expression(&mut self, expression: &mut Expression<'a>) {
        walk_mut::walk_expression(self, expression);
        if let Expression::Identifier(id) = &*expression
            && let Some(own) =
                Self::hole(&id.name, "$e").and_then(|hole| self.holes.expressions.get(hole))
        {
            *expression = own.clone_in(self.allocator);
        }
    }
}

/// Whether [`call_decorators`] wrote the calls of `class`'s decorators.
pub(in crate::lowering) fn calls_its_decorators(class: &Class<'_>) -> bool {
    class.body.body.iter().any(|element| match element {
        ClassElement::MethodDefinition(method) => undecorated(method).is_some(),
        ClassElement::PropertyDefinition(field) => {
            written(&field.key, BEGUN).is_some() || written(&field.key, HELD).is_some()
        }
        _ => false,
    })
}

/// What follows `start` in the name `key`, when this module wrote the name.
fn written<'k>(key: &'k PropertyKey<'_>, start: &str) -> Option<&'k str> {
    let PropertyKey::PrivateIdentifier(id) = key else {
        return None;
    };
    let name = id.name.as_str().strip_prefix(start)?;
    let plain = smelt_hir::declared_private_name(name);
    (plain != name).then_some(plain)
}

/// The name of the decorated method that `method` is the body of.
fn undecorated<'m>(method: &'m MethodDefinition<'_>) -> Option<&'m str> {
    written(&method.key, UNDECORATED)
}

/// The types of the slots of a class ([`ModuleBuilder::decorated_slot_types`]).
#[derive(Default)]
pub(in crate::lowering) struct SlotTypes {
    /// The type of each decorated method, by its name.
    methods: HashMap<String, TypeId>,
    /// The type of each decorated field, by the place of its name.
    fields: HashMap<u32, TypeId>,
}

impl ModuleBuilder<'_> {
    /// What the slots of `class` (of type `class_ty`) hold: a decorated method
    /// at its own type, and what a decorated field's value goes through at the
    /// field's.
    pub(in crate::lowering) fn decorated_slot_types(
        &mut self,
        class: &Class<'_>,
        class_ty: TypeId,
    ) -> Result<SlotTypes, SmeltError> {
        let mut slots = SlotTypes::default();
        if !calls_its_decorators(class) {
            return Ok(slots);
        }
        // One slot is there for every `Box<T>`, so it holds a method of any.
        let own = match self.ctx.krate.types.get(class_ty) {
            Some(Type::Class { args, .. }) => args.clone(),
            _ => Vec::new(),
        };
        let mut any = HashMap::new();
        for argument in own {
            if let Some(&Type::TypeParam { name }) = self.ctx.krate.types.get(argument) {
                any.insert(name, self.erase(ErasureReason::ErasedGeneric));
            }
        }
        let typed: HashSet<u32> = (class.body.body.iter())
            .filter_map(|element| match element {
                ClassElement::PropertyDefinition(slot) => written(&slot.key, BEGUN)
                    .or_else(|| written(&slot.key, READ))
                    .map(|_| slot.key.span().start),
                _ => None,
            })
            .collect();
        for element in &class.body.body {
            match element {
                ClassElement::MethodDefinition(method) => {
                    if let Some(plain) = undecorated(method) {
                        let ty = self.method_signature_function_type(method)?;
                        let ty = self.substitute_type_params(ty, &any);
                        slots.methods.insert(plain.to_owned(), ty);
                    }
                }
                ClassElement::PropertyDefinition(field)
                    if typed.contains(&field.key.span().start)
                        && [BEGUN, READ, WRITTEN]
                            .iter()
                            .all(|slot| written(&field.key, slot).is_none()) =>
                {
                    let key = field.key.span();
                    let ty = if let Some(annotation) = &field.type_annotation {
                        self.ts_type_to_hir(&annotation.type_annotation)?
                    } else {
                        self.checker_binding_type(key.start, key.end)
                            .unwrap_or_else(|| self.erase(ErasureReason::MissingAnnotation))
                    };
                    let ty = self.field_type_with_optional(ty, field.optional);
                    let ty = self.substitute_type_params(ty, &any);
                    slots.fields.insert(key.start, ty);
                }
                _ => {}
            }
        }
        Ok(slots)
    }

    /// The type of the slot `key` names, when it is one of the class being
    /// lowered that holds a function.
    pub(in crate::lowering) fn decorated_slot_type(
        &mut self,
        key: &PropertyKey<'_>,
    ) -> Option<TypeId> {
        if let Some(slot) = written(key, DECORATED) {
            let methods = &self.decorated_slots.methods;
            return methods.get(slot).copied().or_else(|| {
                let (method, kept) = slot.rsplit_once('_')?;
                kept.bytes()
                    .all(|digit| digit.is_ascii_digit())
                    .then(|| methods.get(method).copied())
                    .flatten()
            });
        }
        let field = *self.decorated_slots.fields.get(&key.span().start)?;
        let types = &mut self.ctx.krate.types;
        let function = if written(key, BEGUN).is_some() {
            FunctionType::new(vec![field], field)
        } else if written(key, READ).is_some() {
            FunctionType::new(Vec::new(), field)
        } else if written(key, WRITTEN).is_some() {
            let nothing = types.intern(Type::UNDEFINED);
            FunctionType::new(vec![field], nothing)
        } else {
            return None;
        };
        Some(types.intern(Type::Function(function)))
    }
}
