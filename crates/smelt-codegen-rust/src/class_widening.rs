//! Widened generic class handles: one object behind every instantiation it is
//! seen at.
//!
//! # The defect this closes
//!
//! TypeScript lets a generic class instance flow to an instantiation with
//! other type arguments: `const wide: Parser<unknown> = new Parser<number>()`,
//! a `Parser<number>` element of a `Parser<any>[]`. JavaScript has one object:
//! `wide === p`, a field written through either handle is seen through the
//! other, and a method called through `wide` runs on `p`'s state (and on its
//! subclass's override). The cell of a generated generic class is typed at the
//! arguments it was built with (`ParserInner<f64>`), so a `Parser<SmeltUnknown>`
//! handle cannot hold it, and Smelt used to rebuild a NEW `Parser<SmeltUnknown>`
//! from the fields: a copy.
//!
//! # The representation
//!
//! A *widened* class ([`widened_classes`]) keeps its handle exactly as before
//! (`Parser<V>(Rc<RefCell<ParserInner<V>>>)`, or its hierarchy's trait object),
//! and one no conversion ends at, or a local that holds only objects its function
//! built ([`crate::viewed_handles`]), keeps the direct `Ref<ParserInner<f64>>` path.
//! Its record gains one hidden slot,
//! `__smelt_view: Option<Rc<dyn ParserSmeltView<V>>>`, `None` on every cell a
//! constructor builds. A handle seen at other arguments is a *placeholder*
//! cell whose slot holds a converting view of the original:
//!
//! ```text
//! trait ParserSmeltView<V> { fn smelt_read_items(&self) -> SmeltList<V>; fn smelt_write_items(&self, value: SmeltList<V>); .. }
//! struct ParserSmeltViewOf<V, SmeltWV> { source: Parser<SmeltWV>, root: Rc<dyn Any>, .. }
//! ```
//!
//! - **A conversion between instantiations keeps the object**
//!   (`Parser::<V>::smelt_retarget`): a source already at `V` is that very
//!   handle, a view whose root handle is at `V` unwraps to the root
//!   (narrowing back hands out the original), anything else becomes a
//!   placeholder over a view of it.
//! - **Identity, erasure, class name and checked downcasts** answer the
//!   source's: `===` and `PartialEq` compare `smelt_identity`, erasure and a
//!   hierarchy's cell-trait probes forward through the slot, so `instanceof`
//!   and override dispatch see the constructed class.
//! - **Fields** are read and written through the handle's accessors
//!   (`smelt_read_<f>`/`smelt_write_<f>`) on every handle that may be a
//!   placeholder ([`handle_may_be_view`]). On a real cell an accessor is the record's own
//!   `Ref`/`RefMut` after one inline slot test; on a placeholder it converts
//!   the source's field through the erased carrier with the class's own
//!   per-field adapters, which keep `null` and `undefined` apart, and the write
//!   guard stores the value back when the statement ends. A list field is
//!   linked to the source's array, one array at two element types
//!   (`const items = wide.items; items.push(x)` reaches `p.items`).
//! - **Methods** begin with a forward (`emitter::widened_view`): on a
//!   placeholder the call runs, out of line, as the source instantiation's
//!   erased prototype adapter (`__smelt_method:<name>`), so a method body (and
//!   every `self.0.borrow()` in it) only ever runs on a real cell.
//!
//! A callable field over the class's parameters (a virtual method slot
//! `parse: Rc<dyn Fn(JsString) -> Result_<T>>`) is handed out behind an
//! adapter that converts the arguments and the answer that mention them (a
//! `&T` argument through a converted local, a `&mut T` one converted back
//! after the call). A slot of any other shape has no such adapter; reading it
//! through a placeholder reports the gap (`smelt_widened_view_storage`)
//! instead of reading the placeholder.

#![expect(
    clippy::redundant_pub_crate,
    reason = "widening helpers are shared by the storage emitters and the function emitter"
)]

pub(crate) mod overrides;

use std::collections::{BTreeSet, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirClass, MirField};

use crate::classes::find_class;
use crate::emitter::ViewedMethod;
use crate::rust::RustExpr;
use crate::stray_storage::PlannedViews;
use crate::structural_views::ObjectView;

/// The companion name of a widened class's converting view type.
pub(crate) fn view_type_name(type_name: &str) -> String {
    format!("{type_name}SmeltView")
}

/// The accessor reading `field` (its Rust name) through a widened handle.
pub(crate) fn read_accessor(field: &str) -> String {
    format!("smelt_read_{}", field.trim_start_matches("r#"))
}

/// The accessor writing `field` (its Rust name) through a widened handle.
pub(crate) fn write_accessor(field: &str) -> String {
    format!("smelt_write_{}", field.trim_start_matches("r#"))
}

/// The inherent function erasing `field` (its Rust name) of a widened class at
/// the class's own type parameters.
pub(crate) fn erase_field_fn(field: &str) -> String {
    format!("smelt_erase_field_{}", field.trim_start_matches("r#"))
}

/// The inherent function rebuilding `field` (its Rust name) of a widened class
/// from the erased carrier at the class's own type parameters.
pub(crate) fn extract_field_fn(field: &str) -> String {
    format!("smelt_extract_field_{}", field.trim_start_matches("r#"))
}

/// The prototype key a method or getter named `name` (its source spelling) is
/// erased under; the view forwards a call through it.
pub(crate) fn proto_method_key(name: &str) -> String {
    format!(
        "__smelt_method:{}",
        name.strip_prefix(crate::class_proto::GETTER_PREFIX)
            .unwrap_or(name)
    )
}

/// Whether `ty` mentions the erased type anywhere.
fn mentions_unknown(mir: &Mir, ty: TypeId, seen: &mut HashSet<TypeId>) -> bool {
    if !seen.insert(ty) {
        return false;
    }
    match mir.types.get(ty) {
        Some(Type::Unknown) => true,
        Some(found) => found
            .children()
            .any(|child| mentions_unknown(mir, child, seen)),
        None => false,
    }
}

/// Whether `class` can be widened: a generic instance class stored as a
/// reference class with a plain field record (`classify`), whose handle
/// carries at least one type parameter (`crate::generic_elision`; a class
/// whose parameters are all elided has one handle type for every
/// instantiation).
fn widenable(
    references: &HashSet<Symbol>,
    elision: &crate::generic_elision::TypeParamElision,
    class: &MirClass,
) -> bool {
    class.statics_of.is_none()
        && !elision
            .retain_carried(class.name, class.type_params.iter().collect())
            .is_empty()
        && references.contains(&class.name)
}

/// The generic classes whose instances may be seen at other type arguments
/// than they were built with.
///
/// A class is widened when the program names it at carried arguments
/// mentioning the erased type (`Parser<unknown>`, `Parser<any>`, `Box<unknown[]>`): that is
/// the instantiation any other one can flow to without a cast. It is one too when the
/// program writes to an object through another instantiation than its own, or hands one to
/// a function that erases the type parameters its slot names. Every generic
/// ancestor of a widened class is widened too, so a view can answer its
/// upcasts with views of its own. So is every generic subclass where the program
/// writes through a view: the view runs the methods it overrides ([`overrides`]).
pub(crate) fn widened_classes(
    mir: &Mir,
    references: &HashSet<Symbol>,
    elision: &crate::generic_elision::TypeParamElision,
    planned: &PlannedViews,
) -> HashSet<Symbol> {
    let strays = &planned.strays;
    let mut widened: HashSet<Symbol> = planned
        .views
        .erased_classes(mir)
        .filter(|name| {
            find_class(mir, *name).is_some_and(|class| widenable(references, elision, class))
        })
        .collect();
    for ty in mir.types.all() {
        let Type::Class { name, args } = ty else {
            continue;
        };
        if args.is_empty() || widened.contains(name) {
            continue;
        }
        let Some(class) = find_class(mir, *name) else {
            continue;
        };
        if !widenable(references, elision, class) {
            continue;
        }
        let mut seen = HashSet::new();
        if elision
            .retain_carried(*name, args.iter().collect())
            .into_iter()
            .any(|arg| mentions_unknown(mir, *arg, &mut seen))
            || strays.written_instances().contains(name)
        {
            widened.insert(*name);
        }
    }
    let mut pending: Vec<Symbol> = widened.iter().copied().collect();
    while let Some(name) = pending.pop() {
        let Some(base) = find_class(mir, name)
            .and_then(|class| class.base)
            .and_then(|base| find_class(mir, base))
        else {
            continue;
        };
        if widenable(references, elision, base) && widened.insert(base.name) {
            pending.push(base.name);
        }
    }
    while strays.writes_through_instances() {
        let below: Vec<Symbol> = mir
            .classes
            .iter()
            .filter(|class| class.base.is_some_and(|base| widened.contains(&base)))
            .filter(|class| !widened.contains(&class.name))
            .filter(|class| widenable(references, elision, class))
            .map(|class| class.name)
            .collect();
        if below.is_empty() {
            break;
        }
        widened.extend(below);
    }
    widened
}

/// Whether a handle of widened class type `ty` may hold a converting view: its
/// arguments mention the erased type or a type parameter (a generic body may be
/// instantiated at an erased argument), or a conversion may end at it
/// (`crate::viewed_handles`: a `Some<number | string>` read off an erased value as a
/// `Some<number>`). Any other handle (`Parser<f64>`) holds a cell built at its
/// arguments, or the root a narrowing unwrapped.
pub(crate) fn handle_may_be_view(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    ty: TypeId,
) -> bool {
    let Some(Type::Class { name, args }) = mir.types.get(ty) else {
        return false;
    };
    if !context.is_widened_class(*name) {
        return false;
    }
    let mut seen = HashSet::new();
    context.viewed_handles().contains(&ty)
        || context
            .type_param_elision()
            .retain_carried(*name, args.iter().collect())
            .into_iter()
            .any(|arg| {
                let mut params = HashSet::new();
                crate::generic_bindings::collect_type_param_occurrences(mir, *arg, &mut params);
                !params.is_empty() || mentions_unknown(mir, *arg, &mut seen)
            })
}

/// Whether the type of `field` mentions a type parameter of its class, the type
/// of the handle `ty`: then a view converts it.
pub(crate) fn is_generic_field(mir: &Mir, ty: TypeId, field: Symbol) -> bool {
    let Some(Type::Class { name, .. }) = mir.types.get(ty) else {
        return false;
    };
    let Some(class) = find_class(mir, *name) else {
        return false;
    };
    let mut mentioned = HashSet::new();
    for declared in crate::classes::effective_class_fields(mir, class) {
        if declared.name == field {
            crate::generic_bindings::collect_type_param_occurrences(
                mir,
                declared.ty,
                &mut mentioned,
            );
        }
    }
    class
        .type_params
        .iter()
        .any(|param| mentioned.contains(&param.name))
}

/// One field of a widened class as its accessors spell it.
pub(crate) struct WidenedField {
    /// The Rust field name.
    pub(crate) rust: String,
    /// The field's Rust type at the class's own type parameters.
    pub(crate) ty_text: String,
    /// For an array of data: its element's Rust type and the erasure of one
    /// element bound to `smelt_value` (a reference). A view's array is linked to
    /// the source's, one array at two element types (`SmeltList::into_viewed_list`).
    pub(crate) list_item: Option<(String, String)>,
    /// Whether the field's type mentions the class's type parameters. A field
    /// that does not is the same type at every instantiation, so a view hands
    /// out its source's own guards.
    pub(crate) generic: bool,
    /// The type the struct stores a field with its key's presence at
    /// (`crate::presence_storage`), which is what the accessors lend. A view
    /// converts the value and keeps the presence.
    pub(crate) presence: Option<String>,
    /// A callable field over the class's parameters whose slot takes its
    /// arguments by value: each parameter's and the answer's Rust type, with
    /// whether it mentions the class's parameters. A view hands out the
    /// source's callable behind an adapter converting exactly those.
    pub(crate) callable: Option<CallableSlot>,
    /// For the slot of a method that runs on a view: that method, on `self`.
    pub(crate) method: Option<ViewedMethod>,
    /// For a record over the class's parameters whose handle can be seen at
    /// other type arguments (`crate::view_retarget`): how.
    pub(crate) record: Option<RecordSlot>,
    /// The erasure of the field's value bound to `smelt_value` (a reference),
    /// or `None` for a field the erased carrier cannot take back (a callable
    /// slot): a view leaves its accessors to the record's own, which no view
    /// has, so such a field is never read through a view.
    pub(crate) erase: Option<String>,
    /// For a property that may hold a value its field cannot
    /// (`crate::stray_storage`): how the object that has it is asked.
    pub(crate) kept: Option<KeptValue>,
}

/// How the accessors of a property ask for a value kept beside its field.
pub(crate) struct KeptValue {
    /// The property's key, as a Rust literal.
    key: String,
    /// The cell to borrow for a read, asked first; for a write.
    cells: (String, String),
    /// Whether the read's cell is one made for it, which the accessor cannot lend.
    is_fresh: bool,
    /// Whether untyped code writes the property by the setter of its object, which keeps
    /// what the field cannot hold.
    has_setter: bool,
    /// `smelt_stray`, what the object keeps, as a view answers it at its own type; a
    /// value that type does not have throws.
    seen: String,
}

/// How a callable slot takes one parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SlotPassing {
    /// By value (`T`).
    Value,
    /// By shared reference (`&T`, the slot ABI of a borrowed record).
    Shared,
    /// By mutable reference (`&mut T`, a parameter the callee mutates).
    Mutable,
}

/// One parameter of a callable slot a view adapts.
#[derive(Debug, Clone)]
pub(crate) struct SlotParam {
    /// The parameter's type without its reference (`Value`).
    pub(crate) ty_text: String,
    /// How the slot takes it.
    pub(crate) passing: SlotPassing,
    /// Whether the type mentions the class's parameters (only those convert).
    pub(crate) generic: bool,
}

impl SlotParam {
    /// The parameter as the slot's signature spells it (`&mut SmeltDate`).
    pub(crate) fn spelled(&self) -> String {
        match self.passing {
            SlotPassing::Value => self.ty_text.clone(),
            SlotPassing::Shared => format!("&{}", self.ty_text),
            SlotPassing::Mutable => format!("&mut {}", self.ty_text),
        }
    }
}

/// A slot that holds a function over the class's parameters.
#[derive(Debug, Clone)]
pub(crate) struct CallableSlot {
    /// The function's Rust type (`Rc<dyn Fn(&T)>`).
    ty_text: String,
    /// Its parameters.
    params: Vec<SlotParam>,
    /// Its answer's type, and how the answer goes to the other side.
    answer: (String, Crossing),
    /// Whether a call may throw: the function then answers a `Result`.
    fallible: bool,
    /// Whether the function may be absent (`onError?: (value: T) => void`).
    optional: bool,
}

/// How a value goes from the arguments of one side to those of the other.
#[derive(Debug, Clone)]
enum Crossing {
    /// As it is: its type names none of the class's parameters.
    Same,
    /// Through the erased value.
    Erased,
    /// The record itself, seen at the other arguments.
    Record(Box<RecordSlot>),
    /// The same, for a record whose conversion is being written: the function that is
    /// ([`RecordSlot::function`]).
    Again(String),
    /// The list itself, linked to one of the other items.
    List(Box<ListCrossing>),
    /// As this one does, where there is a value.
    Present(Box<Self>),
}

/// How a list goes from one side to the other.
#[derive(Debug, Clone)]
enum ListCrossing {
    /// Its items, of this type and with this erasure of `smelt_item`, cross as erased
    /// values.
    Erased {
        /// The item's Rust type.
        item: String,
        /// The erasure.
        erase: String,
    },
    /// Each of its items does so by itself.
    Items(Crossing),
}

/// The records whose conversions are being written, each with the function that does it.
type OpenRecords = Vec<(TypeId, String)>;

/// A slot that holds a generic record over the class's parameters.
#[derive(Debug, Clone)]
pub(crate) struct RecordSlot {
    /// The name of the function that converts it, for a record that may give another of
    /// its own kind.
    function: Option<String>,
    /// The record's type as a path (`Hooks::<T>`).
    path: String,
    /// The conversions of its type arguments, one list for either side.
    codecs: String,
    /// The record's properties that are functions over its type arguments.
    callables: Vec<CallableSlot>,
    /// Whether the record may be absent.
    optional: bool,
}

/// `ty_text` without the `Option` around it, and whether there was one.
fn present_text(ty_text: &str) -> (&str, bool) {
    ty_text
        .strip_prefix("Option<")
        .and_then(|inner| inner.strip_suffix('>'))
        .map_or((ty_text, false), |inner| (inner, true))
}

impl CallableSlot {
    /// The slot of type `ty` as `substitution` renders it, when its rendered
    /// signature spells exactly its parameters (each by value, `&` or `&mut`)
    /// and its answer. `mentions` says whether a type names one of the class's
    /// parameters.
    pub(crate) fn of(
        mir: &Mir,
        context: &crate::emitter::EmitContext,
        ty: TypeId,
        substitution: &crate::type_substitution::TypeSubstitution<'_>,
        mentions: &dyn Fn(TypeId) -> bool,
    ) -> Result<Option<Self>, crate::EmitError> {
        let render = |part: TypeId| {
            crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
                mir,
                context,
                part,
                substitution,
            )
        };
        let ty_text = render(ty)?;
        let (slot_ty, (slot_text, optional)) = match mir.types.get(ty) {
            Some(Type::Optional(held, _)) => (*held, present_text(&ty_text)),
            _ => (ty, (ty_text.as_str(), false)),
        };
        let (Some(Type::Function(function)), Some((spelled, answer_text))) =
            (mir.types.get(slot_ty), slot_signature(slot_text))
        else {
            return Ok(None);
        };
        if spelled.len() != function.params.len() {
            return Ok(None);
        }
        let mut params = Vec::new();
        for (param, passed) in function.params.iter().zip(&spelled) {
            let rendered = render(*param)?;
            let passing = if *passed == rendered {
                SlotPassing::Value
            } else if *passed == format!("&mut {rendered}") {
                SlotPassing::Mutable
            } else if *passed == format!("&{rendered}") {
                SlotPassing::Shared
            } else {
                return Ok(None);
            };
            params.push(SlotParam {
                ty_text: rendered,
                passing,
                generic: mentions(*param),
            });
        }
        let answer = render(function.return_ty)?;
        let fallible = answer_text == format!("Result<{answer}, {}>", crate::thrown::ERROR_BOX);
        Ok((fallible || answer == answer_text).then(|| Self {
            ty_text: slot_text.to_owned(),
            params,
            answer: (
                answer,
                if mentions(function.return_ty) {
                    Crossing::Erased
                } else {
                    Crossing::Same
                },
            ),
            fallible,
            optional,
        }))
    }

    /// How it takes each parameter.
    pub(crate) fn passings(&self) -> impl Iterator<Item = SlotPassing> {
        self.params.iter().map(|param| param.passing)
    }

    /// The function's Rust type.
    pub(crate) fn spelled(&self) -> &str {
        &self.ty_text
    }

    /// Whether a call may throw.
    pub(crate) const fn is_fallible(&self) -> bool {
        self.fallible
    }

    /// The function `smelt_slot` of one side as one of the other: each argument
    /// is converted on its way in and the answer on its way out. The result is
    /// spelled at the view's arguments when `to_view`, at the source's
    /// otherwise.
    fn adapter(&self, to_view: bool, idents: &[String]) -> String {
        let convert = |value: &str| Crossing::Erased.text(value, to_view, idents);
        let side = |text: &str| {
            if to_view {
                text.to_owned()
            } else {
                source_side(text, idents)
            }
        };
        let mut declared_params = Vec::new();
        let mut before = String::new();
        let mut passed = Vec::new();
        let mut after = String::new();
        for (index, param) in self.params.iter().enumerate() {
            let arg = format!("smelt_arg{index}");
            declared_params.push(format!("{arg}: {}", side(&param.spelled())));
            if !param.generic {
                passed.push(arg);
                continue;
            }
            let local = format!("smelt_converted{index}");
            match param.passing {
                SlotPassing::Value => passed.push(convert(&arg)),
                SlotPassing::Shared => {
                    before.push_str(&format!(
                        "let {local} = {}; ",
                        convert(&format!("(*{arg}).clone()"))
                    ));
                    passed.push(format!("&{local}"));
                }
                SlotPassing::Mutable => {
                    before.push_str(&format!(
                        "let mut {local} = {}; ",
                        convert(&format!("(*{arg}).clone()"))
                    ));
                    passed.push(format!("&mut {local}"));
                    after.push_str(&format!("*{arg} = {}; ", convert(&local)));
                }
            }
        }
        let call = format!("smelt_slot({})", passed.join(", "));
        let converted = self.answer.1.text("smelt_answer", to_view, idents);
        // What the callee wrote to an argument is kept when it throws too.
        let (answer_ty, answer) = if self.fallible {
            (
                format!(
                    "Result<{}, {}>",
                    side(&self.answer.0),
                    crate::thrown::ERROR_BOX
                ),
                format!("smelt_answer.map(|smelt_answer| {converted})"),
            )
        } else {
            (side(&self.answer.0), converted)
        };
        let adapted = format!(
            "::std::rc::Rc::new(move |{}| -> {answer_ty} {{ {before}let smelt_answer = {call}; {after}{answer} }})",
            declared_params.join(", "),
        );
        if self.optional {
            format!(
                "smelt_slot.map(|smelt_slot| -> {} {{ {adapted} }})",
                side(&self.ty_text)
            )
        } else {
            adapted
        }
    }
}

/// What the types of a class's fields are read and spelled with.
struct ClassTypes<'a> {
    /// The class.
    class: Symbol,
    /// The program.
    mir: &'a Mir,
    /// The crate being written.
    context: &'a crate::emitter::EmitContext,
    /// The class's type parameters.
    scoped: &'a HashSet<Symbol>,
    /// Whether a type names one of them.
    mentions: &'a dyn Fn(TypeId) -> bool,
}

impl ClassTypes<'_> {
    /// The Rust type `ty` is where the class's parameters are spelled.
    fn spelled(&self, ty: TypeId) -> Result<String, crate::EmitError> {
        crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
            self.mir,
            self.context,
            ty,
            &crate::type_substitution::TypeSubstitution::lexical(self.scoped),
        )
    }

    /// The properties of `record`, at `bindings`, that are converted one by one, when
    /// each of them is a function.
    fn callables(
        &self,
        record: Symbol,
        bindings: &crate::generic_bindings::CalleeTypeParamBindings,
        open: &mut OpenRecords,
    ) -> Result<Option<Vec<CallableSlot>>, crate::EmitError> {
        let substitution = crate::type_substitution::TypeSubstitution::lexical(self.scoped);
        let mut slots = Vec::new();
        let mut unnamed = Vec::new();
        for (property, declared) in crate::view_retarget::handed_properties(self.mir, record) {
            // The property's type names the class's parameters, which only the class
            // spells. A union that does and has an enum has no name of its own there.
            let Some(seen) = crate::generic_bindings::substituted_storage_type(
                self.mir,
                declared,
                bindings,
                &|union| self.context.is_stored_union(self.mir, union),
            ) else {
                unnamed.push((property, answer_type(self.mir, declared)));
                continue;
            };
            // Only a function has a conversion written here: a record with any other
            // such property is converted as a whole.
            let Some(callable) =
                CallableSlot::of(self.mir, self.context, seen, &substitution, self.mentions)?
            else {
                return Ok(None);
            };
            slots.push((property, (declared, seen), callable));
        }
        if !unnamed.is_empty() {
            // Each is a function, or the record is converted as a whole as well.
            let given: Option<Vec<_>> = unnamed
                .into_iter()
                .map(|(property, answer)| answer.map(|ty| (property, ty)))
                .collect();
            let copied = given
                .into_iter()
                .flatten()
                .find(|(_, answer)| !self.is_same_erased(*answer));
            return copied.map_or(Ok(None), |(property, answer)| {
                Err(self.lost_writes(record, property, answer))
            });
        }
        let mut callables = Vec::new();
        for (property, (declared, seen), mut callable) in slots {
            let answers = (answer_type(self.mir, declared), answer_type(self.mir, seen));
            if let (Some(given), Some(answer)) = answers {
                let crossing = if self.gives_copied_union(given) {
                    None
                } else {
                    self.answer(answer, open)?
                };
                callable.answer.1 =
                    crossing.ok_or_else(|| self.lost_writes(record, property, given))?;
            }
            callables.push(callable);
        }
        Ok(Some(callables))
    }

    /// Whether a value of type `ty` is the one it was after it went through the erased
    /// value: a type parameter, an instance of a class or a union of such. A promise is
    /// another one then.
    fn is_same_erased(&self, ty: TypeId) -> bool {
        if !crate::generic_bindings::visit_type_params(self.mir, ty, &mut |_| true) {
            return true;
        }
        match self.mir.types.get(ty) {
            Some(Type::Optional(held, _)) => self.is_same_erased(*held),
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.is_same_erased(*arm)),
            Some(Type::Class { name, .. }) => find_class(self.mir, *name).is_some(),
            held => matches!(held, Some(Type::TypeParam { .. })),
        }
    }

    /// Whether `ty` has a union in it with an arm that is another value once it went
    /// through the erased one the union is stored as.
    fn gives_copied_union(&self, ty: TypeId) -> bool {
        self.mir.types.get(ty).is_some_and(|kind| {
            if matches!(kind, Type::Union(_)) {
                return !self.is_same_erased(ty);
            }
            kind.children().any(|child| self.gives_copied_union(child))
        })
    }

    /// The refusal of a class whose view would hand on a copy of the `answer` that the
    /// function `property` of `record` gives.
    fn lost_writes(&self, record: Symbol, property: Symbol, answer: TypeId) -> crate::EmitError {
        let name = |symbol: Symbol| self.mir.symbols.get(symbol).unwrap_or("?");
        let (class, held, function) = (name(self.class), name(record), name(property));
        // A tuple is a copy in generic code too.
        let advice = if holds_tuple(self.mir, answer) {
            String::new()
        } else {
            format!(
                ". Keep the type argument where `{class}` is used, as in `function use<T>(value: {class}<T>)`"
            )
        };
        crate::EmitError::new(format!(
            "class `{class}` is used at other type arguments than it was made with, and what the function `{function}` of the `{held}` it holds gives would be a copy there: a write to it would be lost, and it would not be equal to itself{advice}"
        ))
    }

    /// How the answer `ty` of a function goes to the other side, where that is known to
    /// be right: as it is, or as the record or the list the function gives. `None` for an
    /// answer that would be a copy, or hold one.
    fn answer(
        &self,
        ty: TypeId,
        open: &mut OpenRecords,
    ) -> Result<Option<Crossing>, crate::EmitError> {
        if !(self.mentions)(ty) {
            return Ok(Some(Crossing::Same));
        }
        if self.is_same_erased(ty) {
            return Ok(Some(Crossing::Erased));
        }
        if let Some(Type::List(item)) = self.mir.types.get(ty) {
            let items = match self.answer(*item, open)? {
                None => return Ok(None),
                Some(Crossing::Erased) => ListCrossing::Erased {
                    item: self.spelled(*item)?,
                    erase: crate::emitter::record_coercion::record_field_unknown_expr(
                        self.mir,
                        &RustExpr::path("smelt_item").cloned_value(),
                        *item,
                    )?
                    .into_string(),
                },
                Some(crossing) => ListCrossing::Items(crossing),
            };
            return Ok(Some(Crossing::List(Box::new(items))));
        }
        if let Some((_, function)) = open.iter().find(|(record, _)| *record == ty) {
            return Ok(Some(Crossing::Again(function.clone())));
        }
        if let Some(record) = RecordSlot::of(self, ty, open)? {
            return Ok(Some(Crossing::Record(Box::new(record))));
        }
        let Some(Type::Optional(held, _)) = self.mir.types.get(ty) else {
            return Ok(None);
        };
        Ok(self
            .answer(*held, open)?
            .map(|held_crossing| Crossing::Present(Box::new(held_crossing))))
    }
}

impl Crossing {
    /// `value` of one side as one of the other.
    fn text(&self, value: &str, to_view: bool, idents: &[String]) -> String {
        match self {
            Self::Same => value.to_owned(),
            Self::Erased => format!(
                "SmeltFromUnknown::smelt_from_unknown(IntoSmeltUnknown::into_smelt_unknown({value}))"
            ),
            Self::Record(record) => format!(
                "{{ let smelt_slot = {value}; {} }}",
                record.retarget(to_view, idents)
            ),
            Self::Again(function) => called_between(function, to_view, idents, value),
            Self::List(items) => items.text(value, to_view, idents),
            Self::Present(held) => format!(
                "{value}.map(|smelt_item| {})",
                held.text("smelt_item", to_view, idents)
            ),
        }
    }
}

impl ListCrossing {
    /// The list `value` of one side as the same array of the other.
    fn text(&self, value: &str, to_view: bool, idents: &[String]) -> String {
        match self {
            Self::Erased { item, erase } => {
                let erasure = |own: &str| format!("|smelt_item: &{own}| {erase}");
                let source = source_side(item, idents);
                let (from, to) = if to_view {
                    (erasure(&source), erasure(item))
                } else {
                    (erasure(item), erasure(&source))
                };
                format!("{value}.into_viewed_list({from}, {to})")
            }
            Self::Items(item) => format!(
                "{value}.linked_view(|smelt_item| Ok({}), |smelt_item| Ok({}), ::std::rc::Rc::new(|_, _, _, _, _| ()), |smelt_step| smelt_step())",
                item.text("smelt_item", to_view, idents),
                item.text("smelt_item", !to_view, idents)
            ),
        }
    }
}

/// A call of `function`, generic over the class's parameters of the side it converts to
/// and then those of the other.
fn called_between(function: &str, to_view: bool, idents: &[String], value: &str) -> String {
    let own = idents.join(", ");
    let source = source_side(&own, idents);
    let arguments = if to_view {
        format!("{own}, {source}")
    } else {
        format!("{source}, {own}")
    };
    format!("{function}::<{arguments}>({value})")
}

impl RecordSlot {
    /// The slot of type `ty`, when it holds a record whose handle can be seen at
    /// other type arguments and each of the record's functions can be adapted.
    ///
    /// `open` are the records this one is found in.
    fn of(
        types: &ClassTypes<'_>,
        ty: TypeId,
        open: &mut OpenRecords,
    ) -> Result<Option<Self>, crate::EmitError> {
        let &ClassTypes { mir, context, .. } = types;
        let found = generic_record(mir, ty).filter(|_| (types.mentions)(ty));
        let Some((record, args)) = found else {
            return Ok(None);
        };
        if !context.structural_views().retargets(record) {
            return Ok(None);
        }
        let params = crate::structural_views::record_type_params(mir, record);
        let mut bindings =
            crate::generic_bindings::CalleeTypeParamBindings::unbound(params.iter().copied());
        for (param, arg) in params.iter().zip(args) {
            bindings.state(*param, *arg);
        }
        let function = crate::view_retarget::holds_itself(mir, record)
            .then(|| format!("smelt_seen_record{}", open.len()));
        let outer = open.len();
        open.extend(function.iter().map(|name| (ty, name.clone())));
        let adapted = types.callables(record, &bindings, open)?;
        open.truncate(outer);
        let Some(callables) = adapted else {
            return Ok(None);
        };
        let ty_text = types.spelled(ty)?;
        let (present, optional) = present_text(&ty_text);
        let codecs = crate::view_retarget::codec_tuple(
            context,
            record,
            vec![crate::view_retarget::DEFAULT_CODEC.to_owned(); params.len()],
        );
        Ok(Some(Self {
            function,
            path: present.replacen('<', "::<", 1),
            codecs,
            callables,
            optional,
        }))
    }

    /// The record `smelt_slot` of one side as the other sees it: at the view's
    /// arguments when `to_view`, at the source's otherwise.
    fn retarget(&self, to_view: bool, idents: &[String]) -> String {
        let Some(function) = &self.function else {
            return self.conversion(to_view, idents);
        };
        let own = self.path.replacen("::<", "<", 1);
        let held = if self.optional {
            format!("Option<{own}>")
        } else {
            own
        };
        let declared: Vec<String> = idents
            .iter()
            .cloned()
            .chain(idents.iter().map(|ident| source_side(ident, idents)))
            .map(|ident| format!("{ident}: {}", crate::classes::GENERATED_TYPE_PARAM_BOUNDS))
            .collect();
        format!(
            "{{ fn {function}<{}>(smelt_slot: {}) -> {held} {{ {} }} {} }}",
            declared.join(", "),
            source_side(&held, idents),
            self.conversion(true, idents),
            called_between(function, to_view, idents, "smelt_slot")
        )
    }

    /// The expression [`Self::retarget`] is, where no function is called again.
    fn conversion(&self, to_view: bool, idents: &[String]) -> String {
        let path = if to_view {
            self.path.clone()
        } else {
            source_side(&self.path, idents)
        };
        let conversions: String = self
            .callables
            .iter()
            .flat_map(|callable| {
                let there = callable.adapter(to_view, idents);
                let back = callable.adapter(!to_view, idents);
                [
                    "(|smelt_slot| ".to_owned(),
                    there,
                    ", |smelt_slot| ".to_owned(),
                    back,
                    "), ".to_owned(),
                ]
            })
            .collect();
        let handed = if conversions.is_empty() {
            String::new()
        } else {
            format!(", ({conversions})")
        };
        let seen = format!(
            "{path}::smelt_retarget_as(smelt_slot, {codecs}, {codecs}{handed})",
            codecs = self.codecs
        );
        if self.optional {
            format!("smelt_slot.map(|smelt_slot| {seen})")
        } else {
            seen
        }
    }
}

/// The generic record a slot of type `ty` holds, or may hold, and its type
/// arguments.
fn generic_record(mir: &Mir, ty: TypeId) -> Option<(Symbol, &[TypeId])> {
    let held = mir.types.get(ty)?;
    if let Type::Optional(present, _) = held {
        return generic_record(mir, *present);
    }
    if let Type::Class { name, args } = held
        && !args.is_empty()
    {
        return Some((*name, args));
    }
    None
}

/// Whether `ty` is a tuple or has one in it.
fn holds_tuple(mir: &Mir, ty: TypeId) -> bool {
    mir.types.get(ty).is_some_and(|kind| {
        matches!(kind, Type::Tuple(_)) || kind.children().any(|part| holds_tuple(mir, part))
    })
}

/// What a function of type `ty`, or an optional one, answers.
fn answer_type(mir: &Mir, ty: TypeId) -> Option<TypeId> {
    let slot = mir.types.get(ty)?;
    if let Type::Optional(held, _) = slot {
        return answer_type(mir, *held);
    }
    if let Type::Function(function) = slot {
        return Some(function.return_ty);
    }
    None
}

/// The records in `found`, with those the functions of each give, by themselves or in a
/// list. One that cannot be written at other type arguments is a copy there, and is left
/// out.
pub(crate) fn given_records(mir: &Mir, found: impl IntoIterator<Item = Symbol>) -> HashSet<Symbol> {
    let mut pending: Vec<Symbol> = found.into_iter().collect();
    let mut records = HashSet::new();
    while let Some(record) = pending.pop() {
        if records.insert(record) {
            pending.extend(
                crate::view_retarget::handed_properties(mir, record)
                    .into_iter()
                    .filter_map(|(_, ty)| answer_type(mir, ty))
                    .filter_map(|answer| generic_record(mir, given_type(mir, answer)))
                    .map(|(given, _)| given)
                    .filter(|given| crate::view_retarget::is_typed_at_any_arguments(mir, *given)),
            );
        }
    }
    records
}

/// What a list of type `ty` holds in the end, or a function gives, or `ty` itself.
fn given_type(mir: &Mir, ty: TypeId) -> TypeId {
    match mir.types.get(ty) {
        Some(Type::List(item) | Type::Optional(item, _)) => given_type(mir, *item),
        Some(Type::Function(function)) => given_type(mir, function.return_ty),
        _ => ty,
    }
}

/// The generic records a class that may be widened ([`widened_classes`]) holds in
/// a field whose type names the class's parameters: a view of the class sees each
/// at its own arguments. An object of each class in `crossed` is handed to a function that
/// erases those. Asked before the reference classes are known, so a class
/// that turns out to be no reference is counted too.
pub(crate) fn viewed_records(mir: &Mir, crossed: impl Iterator<Item = Symbol>) -> HashSet<Symbol> {
    let mut named: HashSet<Symbol> = crossed.collect();
    for ty in mir.types.all() {
        if let Type::Class { name, args } = ty
            && !named.contains(name)
            && args
                .iter()
                .any(|arg| mentions_unknown(mir, *arg, &mut HashSet::new()))
        {
            named.insert(*name);
        }
    }
    let held = named
        .iter()
        .filter_map(|name| find_class(mir, *name))
        .flat_map(|class| crate::classes::effective_class_fields(mir, class))
        .filter(|field| crate::generic_bindings::visit_type_params(mir, field.ty, &mut |_| true))
        .filter_map(|field| generic_record(mir, field.ty).map(|(record, _)| record));
    given_records(mir, held)
}

/// The top-level comma-separated parameter list of the rendered slot type
/// `::std::rc::Rc<dyn Fn(A, B<C, D>) -> R>`, and its return text (`()` when the
/// signature has none); `None` for any other shape.
fn slot_signature(ty_text: &str) -> Option<(Vec<String>, String)> {
    let inner = ty_text
        .strip_prefix("::std::rc::Rc<dyn Fn(")?
        .strip_suffix('>')?;
    let mut depth = 0usize;
    let mut params = Vec::new();
    let mut current = String::new();
    let mut tail = None;
    for (index, ch) in inner.char_indices() {
        match ch {
            '<' | '(' | '[' => depth = depth.checked_add(1)?,
            // The arrow of a function among the parameters closes nothing.
            '>' if current.ends_with('-') => {}
            '>' | ']' => depth = depth.checked_sub(1)?,
            ')' if depth == 0 => {
                tail = Some(inner.get(index.checked_add(1)?..)?);
                break;
            }
            ')' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                params.push(current.trim().to_owned());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    if !current.trim().is_empty() {
        params.push(current.trim().to_owned());
    }
    let after = tail?.trim();
    let ret = if after.is_empty() {
        "()".to_owned()
    } else {
        after.strip_prefix("->")?.trim().to_owned()
    };
    Some((params, ret))
}

impl KeptValue {
    /// That of the property `own` of `class`, stored as the field `rust` of the type
    /// `ty_text`, with its presence when `keyed`.
    fn of(
        mir: &Mir,
        context: &crate::emitter::EmitContext,
        (class, own): (Symbol, &MirField),
        (rust, ty_text): (&str, &str),
        keyed: bool,
    ) -> Result<Self, crate::EmitError> {
        use crate::stray_storage::{key_text, records, seen_text, typed_cell};
        let place = |fresh: &str| format!("{fresh}.borrow_mut().{rust}");
        let owner = records::Owner {
            cell: "self.0",
            handle: "Self",
            place: &place,
            keyed,
        };
        let fresh = records::typed_read(mir, context, &owner, (own, ty_text))?;
        Ok(Self {
            key: key_text(mir, own.name),
            is_fresh: fresh.is_some(),
            has_setter: context.is_live_class(class)
                && (context.erased_view_write_through()
                    || context.strays().writes_through(mir, class)),
            seen: seen_text(
                mir,
                own.name,
                own.ty,
                "SmeltFromUnknown::smelt_from_unknown(smelt_present)",
                keyed,
            ),
            cells: (
                fresh.unwrap_or_else(|| typed_cell(mir, "self.0", own, false)),
                typed_cell(mir, "self.0", own, true),
            ),
        })
    }

    /// The property as a view reads it: what the object keeps for it, else `field`, its
    /// field's value converted.
    fn view_read_text(&self, field: &str) -> String {
        format!(
            "match smelt_stray_get(self.source.smelt_identity() as usize, {}) {{ Some(smelt_stray) => {}, None => {{ {field} }} }}",
            self.key, self.seen
        )
    }

    /// What a view does first with a write of the property, `erased` as an untyped value,
    /// if `when`: `holder.value = "text"`, where `holder` is a `Holder<unknown>` built
    /// with a number.
    fn view_write_text(&self, when: Option<&str>, erased: &str) -> String {
        if !self.has_setter {
            return String::new();
        }
        let given = format!(
            "return self.{KEPT_SETTER}(smelt_text!({}), {erased});",
            self.key
        );
        when.map_or_else(
            || format!("{given} "),
            |test| format!("if {test} {{ {given} }} "),
        )
    }
}

/// The method of a view that gives a property of the object behind it an untyped value:
/// the object keeps one that its field cannot hold.
const KEPT_SETTER: &str = "smelt_set_kept";

/// The fields of widened `class` (its own and every inherited one, each at the
/// type its declaring level stores it at).
pub(crate) fn widened_fields(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
) -> Result<Vec<WidenedField>, crate::EmitError> {
    let scoped: HashSet<Symbol> = class.type_params.iter().map(|param| param.name).collect();
    let host = mir
        .functions
        .first()
        .ok_or_else(|| crate::EmitError::new("a class needs a function to render in"))?;
    let emitter = crate::emitter::FunctionEmitter::for_record_item(mir, context, host, class.name)?;
    let mut fields = Vec::new();
    for field in crate::classes::effective_class_fields(mir, class) {
        let stored_ty = crate::class_polymorphism::redeclared_field_storage(
            mir, context, class.name, field.name,
        )
        .unwrap_or(field.ty);
        let ty_text = crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
            mir,
            context,
            stored_ty,
            &crate::type_substitution::TypeSubstitution::lexical(&scoped),
        )?;
        // A container of functions, and a dictionary, are read and written as the
        // one object they are.
        let shared = context.stored_shapes().container_erasure(
            mir,
            context,
            stored_ty,
            &scoped,
            "smelt_value.clone()",
        )?;
        let erase = if shared.is_some() {
            shared
        } else if crate::classes::type_holds_function(
            mir,
            stored_ty,
            crate::classes::NominalStorage::Opaque,
        ) {
            None
        } else if matches!(
            mir.types.get(stored_ty),
            Some(Type::Dict(..) | Type::JsMap(..) | Type::Set(_))
        ) {
            Some("SmeltSharedErasure::smelt_shared_erasure(smelt_value.clone())".to_owned())
        } else {
            crate::emitter::record_coercion::record_field_unknown_expr(
                mir,
                &RustExpr::path("smelt_value").cloned_value(),
                stored_ty,
            )
            .ok()
            .map(RustExpr::into_string)
        };
        let mentions = |ty: TypeId| {
            let mut found = HashSet::new();
            crate::generic_bindings::collect_type_param_occurrences(mir, ty, &mut found);
            found.iter().any(|param| scoped.contains(param))
        };
        let render = |ty: TypeId| {
            crate::emitter::FunctionEmitter::type_text_for_with_scoped_type_params(
                mir,
                context,
                ty,
                &crate::type_substitution::TypeSubstitution::lexical(&scoped),
            )
        };
        let callable = CallableSlot::of(
            mir,
            context,
            stored_ty,
            &crate::type_substitution::TypeSubstitution::lexical(&scoped),
            &mentions,
        )?;
        let types = ClassTypes {
            class: class.name,
            mir,
            context,
            scoped: &scoped,
            mentions: &mentions,
        };
        let record = RecordSlot::of(&types, stored_ty, &mut Vec::new())?;
        let mut mentioned = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(mir, stored_ty, &mut mentioned);
        let list_item = match mir.types.get(stored_ty) {
            Some(Type::List(item)) if erase.is_some() => {
                let holds_function = crate::classes::type_holds_function(
                    mir,
                    *item,
                    crate::classes::NominalStorage::Opaque,
                );
                let erased = if holds_function {
                    "SmeltSharedErasure::smelt_shared_erasure(smelt_value.clone())".to_owned()
                } else {
                    crate::emitter::record_coercion::record_field_unknown_expr(
                        mir,
                        &RustExpr::path("smelt_value").cloned_value(),
                        *item,
                    )?
                    .into_string()
                };
                Some((render(*item)?, erased))
            }
            _ => None,
        };
        let presence = crate::presence_storage::is_presence_field(mir, class.name, field.name)
            .then(|| render(crate::presence_storage::stored_value_type(mir, stored_ty)))
            .transpose()?
            .map(|value_ty| crate::presence_storage::storage_type_text(&value_ty));
        let rust = context.names().field(mir, field.name).into_string();
        let own = MirField {
            ty: stored_ty,
            ..field
        };
        let kept = context
            .strays()
            .stores(class.name, field.name)
            .then(|| {
                KeptValue::of(
                    mir,
                    context,
                    (class.name, &own),
                    (&rust, &ty_text),
                    presence.is_some(),
                )
            })
            .transpose()?;
        fields.push(WidenedField {
            rust,
            ty_text,
            list_item,
            generic: mentioned.iter().any(|param| scoped.contains(param)),
            presence,
            callable,
            method: emitter.viewed_slot(class, field.name)?,
            record,
            erase,
            kept,
        });
    }
    Ok(fields)
}

/// What the generic list `text` holds between its outer `<` and `>`; its last
/// bound can end in a `>` of its own.
pub(crate) fn between_brackets(text: &str) -> &str {
    text.strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or(text)
}

/// `text` with every whole-word occurrence of a parameter in `idents` renamed
/// to its source-side spelling (`SmeltW<ident>`), the view's second set of
/// parameters.
pub(crate) fn source_side(text: &str, idents: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |pending: &mut String, written: &mut String| {
        if idents.iter().any(|ident| ident == pending) {
            written.push_str("SmeltW");
        }
        written.push_str(pending);
        pending.clear();
    };
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            word.push(ch);
        } else {
            flush(&mut word, &mut out);
            out.push(ch);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// What [`widened_items_text`] needs about the class being emitted.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about the emitted class, each read by one part of the text"
)]
pub(crate) struct WidenedClass<'a> {
    /// The handle type's Rust name (`Parser`).
    pub(crate) name: &'a str,
    /// The carried type parameter identifiers (`["V"]`).
    pub(crate) idents: &'a [String],
    /// The bounded generics of the class's impls (`<V: Clone + ..>`).
    pub(crate) impl_generics: &'a str,
    /// The class's type arguments at its own parameters (`<V>`).
    pub(crate) type_args: &'a str,
    /// The class's source name, for the gap report.
    pub(crate) source_name: &'a str,
    /// Whether the class is a polymorphic handle (`crate::class_polymorphism`):
    /// the view then also answers the cell-trait probes.
    pub(crate) polymorphic: bool,
    /// Whether the class has a cell trait of its own: a polymorphic class
    /// upcasts through its trait's `smelt_as_<ancestor>`, a leaf subclass by
    /// unsizing its concrete cell.
    pub(crate) own_trait: bool,
    /// The cell-trait upcasts toward polymorphic ancestors: the method name,
    /// the ancestor's handle type name and its arguments at this class's
    /// parameters (`""` for a non-generic ancestor).
    pub(crate) upcasts: Vec<(String, String, String)>,
    /// The conversions toward the interfaces its objects are seen as.
    pub(crate) object_views: Vec<ObjectView>,
    /// Whether the crate erases (the view forwards erasure and methods).
    pub(crate) needs_unknown: bool,
    /// Whether the class emits `__smelt_proto_entries`, which the view
    /// forwards method calls through.
    pub(crate) has_proto_entries: bool,
    /// The instantiations a placeholder can exist at ([`viewable_instantiations`]).
    pub(crate) viewable: Vec<String>,
    /// The subclasses a view hands its object as, where it tells the class of the
    /// object ([`overrides`]).
    pub(crate) subclasses: Option<Vec<overrides::Subclass>>,
}

/// The hidden view slot's Rust type for widened class `name` at `type_args`.
pub(crate) fn view_slot_type(name: &str, type_args: &str) -> String {
    format!(
        "Option<::std::rc::Rc<dyn {}{type_args}>>",
        view_type_name(name)
    )
}

/// The Rust field holding a widened record's view slot.
pub(crate) const VIEW_SLOT_FIELD: &str = "__smelt_view";

/// The view-slot forward a cell-trait method of a widened class's own cell
/// begins with: a placeholder answers through its view.
pub(crate) fn cell_forward(call: &str) -> String {
    format!(
        "if let Some(smelt_view) = ::std::cell::RefCell::borrow(&self).{VIEW_SLOT_FIELD}.clone() {{ return smelt_view.{call}; }} "
    )
}

/// The view trait, the view type and its impl, and the class's inherent
/// accessors, per-field adapters, identity and `smelt_retarget`
/// (`crate::class_widening`).
pub(crate) fn widened_items_text(class: &WidenedClass<'_>, fields: &[WidenedField]) -> String {
    let WidenedClass {
        name,
        idents,
        impl_generics,
        type_args,
        source_name,
        polymorphic,
        own_trait,
        upcasts,
        object_views,
        needs_unknown,
        has_proto_entries,
        viewable,
        subclasses,
    } = class;
    let may_view = if viewable.is_empty() {
        "false".to_owned()
    } else {
        viewable
            .iter()
            .map(|handle| format!("smelt_self == ::std::any::TypeId::of::<{handle}>()"))
            .collect::<Vec<_>>()
            .join(" || ")
    };
    let view_trait = view_type_name(name);
    let view = format!("{view_trait}Of");
    let source_args = source_side(type_args, idents);
    let source_idents: Vec<String> = idents
        .iter()
        .map(|ident| format!("SmeltW{ident}"))
        .collect();
    let view_params = format!("<{}, {}>", idents.join(", "), source_idents.join(", "));
    let source_bounds = source_side(impl_generics, idents);
    let view_generics = format!(
        "<{}, {}>",
        between_brackets(impl_generics),
        between_brackets(&source_bounds)
    );
    let source_generics = &source_bounds;
    let gap = format!("smelt_widened_view_storage({source_name:?})");
    // The view trait (object-safe, per instantiation) and its impl over a
    // source at other arguments.
    let mut declared = vec![
        "fn smelt_identity(&self) -> *const ();".to_owned(),
        "fn smelt_root(&self) -> ::std::rc::Rc<dyn ::std::any::Any>;".to_owned(),
    ];
    let mut implemented = vec![
        "fn smelt_identity(&self) -> *const () { self.source.smelt_identity() }".to_owned(),
        "fn smelt_root(&self) -> ::std::rc::Rc<dyn ::std::any::Any> { ::std::rc::Rc::clone(&self.root) }".to_owned(),
    ];
    if *needs_unknown {
        declared.push("fn smelt_erase(&self) -> SmeltUnknown;".to_owned());
        implemented.push(
            "fn smelt_erase(&self) -> SmeltUnknown { IntoSmeltUnknown::into_smelt_unknown(self.source.clone()) }".to_owned(),
        );
        if *has_proto_entries {
            declared.push("fn smelt_method(&self, name: &str) -> Option<SmeltUnknown>;".to_owned());
            implemented.push(
                "fn smelt_method(&self, name: &str) -> Option<SmeltUnknown> { self.source.__smelt_proto_entries().into_iter().find_map(|(key, value)| (key == name).then_some(value)).and_then(|value| match value { SmeltUnknown::Object(smelt_getter) => smelt_getter.get(\"__smelt_get\").cloned(), smelt_method => Some(smelt_method) }) }".to_owned(),
            );
        }
    }
    if *polymorphic {
        declared.push("fn smelt_any(&self) -> ::std::rc::Rc<dyn ::std::any::Any>;".to_owned());
        // The cell of a class without subclasses implements the trait of each ancestor, and
        // every one of those has these two.
        let cell = match upcasts.first() {
            Some((_, ancestor, args)) if !*own_trait && upcasts.len() > 1 => format!(
                "<_ as {}{}>::",
                crate::class_polymorphism::cell_trait_name(ancestor),
                source_side(args, idents)
            ),
            _ => String::new(),
        };
        let (any, class_name) = if cell.is_empty() {
            (
                "::std::rc::Rc::clone(&self.source.0).smelt_any()".to_owned(),
                "self.source.0.smelt_class_name()".to_owned(),
            )
        } else {
            (
                format!("{cell}smelt_any(::std::rc::Rc::clone(&self.source.0))"),
                format!("{cell}smelt_class_name(&*self.source.0)"),
            )
        };
        implemented.push(format!(
            "fn smelt_any(&self) -> ::std::rc::Rc<dyn ::std::any::Any> {{ {any} }}"
        ));
        declared.push("fn smelt_class_name(&self) -> &'static str;".to_owned());
        implemented.push(format!(
            "fn smelt_class_name(&self) -> &'static str {{ {class_name} }}"
        ));
        for (method, ancestor, ancestor_args) in upcasts {
            let ancestor_cell = crate::class_polymorphism::cell_trait_name(ancestor);
            declared.push(format!(
                "fn {method}(&self) -> ::std::rc::Rc<dyn {ancestor_cell}{ancestor_args}>;"
            ));
            let source_cell = if *own_trait {
                format!("::std::rc::Rc::clone(&self.source.0).{method}()")
            } else {
                "self.source.0.clone()".to_owned()
            };
            let body = if ancestor_args.is_empty() {
                source_cell
            } else {
                format!(
                    "{ancestor}::{ancestor_args}::smelt_retarget({ancestor}::{}({source_cell})).0",
                    source_side(ancestor_args, idents)
                )
            };
            implemented.push(format!(
                "fn {method}(&self) -> ::std::rc::Rc<dyn {ancestor_cell}{ancestor_args}> {{ {body} }}"
            ));
        }
    }
    if let Some(below) = subclasses {
        let (signature, body) = overrides::own_class_text(idents, below);
        declared.push(signature);
        implemented.push(body);
    }
    if fields
        .iter()
        .filter_map(|field| field.kept.as_ref())
        .any(|kept| kept.has_setter)
    {
        let signature =
            format!("fn {KEPT_SETTER}(&self, key: &'static JsString, value: SmeltUnknown)");
        declared.push(format!("{signature};"));
        // The object behind another view is asked through that one.
        implemented.push(format!(
            "{signature} {{ if let Some(smelt_view) = self.source.smelt_view() {{ return smelt_view.{KEPT_SETTER}(key, value); }} let smelt_live: ::std::rc::Rc<dyn SmeltLiveObject> = ::std::rc::Rc::new(self.source.clone()); smelt_live_set(&smelt_live, key, value); }}"
        ));
    }
    // The handle's accessors and the class's per-field adapters.
    let mut inherent = String::new();
    for ObjectView {
        method,
        answers,
        own,
    } in object_views
    {
        declared.push(format!("fn {method}(&self) -> {answers};"));
        implemented.push(format!(
            "fn {method}(&self) -> {answers} {{ self.source.{method}() }}"
        ));
        inherent.push_str(&format!(
            "    /// The object itself, as the interface.\n    #[allow(dead_code)]\n    fn {method}(&self) -> {answers} {{ if let Some(smelt_view) = self.smelt_view() {{ return smelt_view.{method}(); }} {own} }}\n"
        ));
    }
    for field in fields {
        let WidenedField {
            rust,
            ty_text,
            list_item,
            generic,
            presence,
            callable: held_callable,
            method,
            record: held_record,
            erase,
            kept,
        } = field;
        let read = read_accessor(rust);
        let write = write_accessor(rust);
        let (view_read, view_write) = (format!("{read}_view"), format!("{write}_view"));
        let slot_ty = presence.as_ref().unwrap_or(ty_text);
        // A field stored with its presence is converted inside it.
        let converted = |held: &str, conversion: &str| {
            if presence.is_some() {
                format!("({held}).map(|smelt_slot| {{ {conversion} }})")
            } else {
                format!("let smelt_slot = {held}; {conversion}")
            }
        };
        // What a placeholder answers: the source's own value for a field typed
        // alike at every instantiation, a conversion through the erased
        // carrier otherwise, the gap for a callable over the parameters.
        let forwarded = if !generic {
            declared.push(format!("fn {view_read}(&self) -> {slot_ty};"));
            declared.push(format!("fn {view_write}(&self, value: {slot_ty});"));
            implemented.push(format!(
                "fn {view_read}(&self) -> {slot_ty} {{ self.source.{read}().clone() }}"
            ));
            implemented.push(format!(
                "fn {view_write}(&self, value: {slot_ty}) {{ *self.source.{write}() = value; }}"
            ));
            true
        } else if let Some(record) = held_record {
            // The source's record itself, seen at this view's arguments.
            declared.push(format!("fn {view_read}(&self) -> {slot_ty};"));
            declared.push(format!("fn {view_write}(&self, value: {slot_ty});"));
            implemented.push(format!(
                "fn {view_read}(&self) -> {slot_ty} {{ {} }}",
                converted(
                    &format!("self.source.{read}().clone()"),
                    &record.retarget(true, idents)
                )
            ));
            implemented.push(format!(
                "fn {view_write}(&self, value: {slot_ty}) {{ *self.source.{write}() = {{ {} }}; }}",
                converted("value", &record.retarget(false, idents))
            ));
            true
        } else if let Some(erase_text) = erase {
            // Genuine dynamic boundary (`WIDENED_VIEW_MARKERS`): the field is
            // read at type arguments the object was not built with, and the
            // erased carrier is the only value both instantiations name. The
            // adapters are the class's own erasure and recovery, so `null`
            // and `undefined` stay apart.
            let erase_fn = erase_field_fn(rust);
            let extract_fn = extract_field_fn(rust);
            inherent.push_str(&format!(
                "    #[allow(dead_code)]\n    fn {erase_fn}(smelt_value: &{ty_text}) -> SmeltUnknown {{ {erase_text} }}\n    #[allow(dead_code)]\n    fn {extract_fn}(smelt_value: SmeltUnknown) -> {ty_text} {{ SmeltFromUnknown::smelt_from_unknown(smelt_value) }}\n"
            ));
            let (read_body, write_body) = if let Some((item_text, item_erase)) = list_item {
                // One array at two element types: what either side writes, the
                // other reads. An array stored through the view is the source's
                // new array, linked the same way.
                let item_fn = format!("{erase_fn}_item");
                inherent.push_str(&format!(
                    "    #[allow(dead_code)]\n    fn {item_fn}(smelt_value: &{item_text}) -> SmeltUnknown {{ {item_erase} }}\n"
                ));
                let (own_erase, view_erase) = (
                    format!("{name}::{source_args}::{item_fn}"),
                    format!("{name}::{type_args}::{item_fn}"),
                );
                (
                    format!(
                        "let smelt_source = self.source.{read}().clone(); smelt_source.into_viewed_list({own_erase}, {view_erase})"
                    ),
                    format!(
                        "if self.source.{read}().id() == value.id() {{ return; }} let smelt_stored = value.into_viewed_list({view_erase}, {own_erase}); *self.source.{write}() = smelt_stored;"
                    ),
                )
            } else if presence.is_some() {
                (
                    converted(
                        &format!("self.source.{read}().clone()"),
                        &format!(
                            "{name}::{type_args}::{extract_fn}({name}::{source_args}::{erase_fn}(&smelt_slot))"
                        ),
                    ),
                    format!(
                        "{}*self.source.{write}() = {};",
                        kept.as_ref()
                            .map_or_else(String::new, |it| it.view_write_text(
                                Some("value.is_present()"),
                                &format!("{name}::{type_args}::{erase_fn}(value.value())")
                            )),
                        converted(
                            "value",
                            &format!(
                                "{name}::{source_args}::{extract_fn}({name}::{type_args}::{erase_fn}(&smelt_slot))"
                            )
                        )
                    ),
                )
            } else {
                (
                    format!(
                        "let smelt_source = self.source.{read}(); {name}::{type_args}::{extract_fn}({name}::{source_args}::{erase_fn}(&*smelt_source))"
                    ),
                    format!(
                        "{}*self.source.{write}() = {name}::{source_args}::{extract_fn}({name}::{type_args}::{erase_fn}(&value));",
                        kept.as_ref()
                            .map_or_else(String::new, |it| it.view_write_text(
                                None,
                                &format!("{name}::{type_args}::{erase_fn}(&value)")
                            ))
                    ),
                )
            };
            let seen_body = match kept {
                Some(value) => value.view_read_text(&read_body),
                None => read_body,
            };
            declared.push(format!("fn {view_read}(&self) -> {slot_ty};"));
            declared.push(format!("fn {view_write}(&self, value: {slot_ty});"));
            implemented.push(format!(
                "fn {view_read}(&self) -> {slot_ty} {{ {seen_body} }}"
            ));
            implemented.push(format!(
                "fn {view_write}(&self, value: {slot_ty}) {{ {write_body} }}"
            ));
            true
        } else if let Some(callable) = held_callable {
            // The source's callable behind an adapter: each argument at this
            // view's arguments goes to the source's, the answer comes back.
            declared.push(format!("fn {view_read}(&self) -> {slot_ty};"));
            declared.push(format!("fn {view_write}(&self, value: {slot_ty});"));
            let seen = converted(
                &format!("self.source.{read}().clone()"),
                &callable.adapter(true, idents),
            );
            let given = converted("value", &callable.adapter(false, idents));
            // A function assigned through this view is the one it answers again.
            let (read_body, write_body) = if matches!(method, Some(ViewedMethod::Asked { .. })) {
                (
                    format!(
                        "smelt_restore_function_origin::<{slot_ty}>(&*self.source.{read}()).unwrap_or_else(|| {{ {seen} }})"
                    ),
                    format!(
                        "let smelt_origin = value.clone(); let smelt_given: {} = {{ {given} }}; smelt_register_function_origin(&smelt_given, smelt_origin); smelt_given",
                        source_side(slot_ty, idents)
                    ),
                )
            } else {
                (seen, given)
            };
            implemented.push(format!(
                "fn {view_read}(&self) -> {slot_ty} {{ {read_body} }}"
            ));
            implemented.push(format!(
                "fn {view_write}(&self, value: {slot_ty}) {{ *self.source.{write}() = {{ {write_body} }}; }}"
            ));
            true
        } else {
            false
        };
        if let Some(ViewedMethod::Asked { identity, .. }) = method {
            let own = if *own_trait {
                format!(
                    "self.source.0.{}()",
                    crate::class_polymorphism::slot_method_name(rust)
                )
            } else {
                identity.delimited().to_owned()
            };
            declared.push(format!("fn {read}_is_method(&self) -> bool;"));
            implemented.push(format!(
                "fn {read}_is_method(&self) -> bool {{ if let Some(smelt_view) = self.source.smelt_view() {{ return smelt_view.{read}_is_method(); }} smelt_is_method(&*self.source.{read}(), &{own}) }}"
            ));
        }
        let (on_read, on_write) = if forwarded {
            (
                match method {
                    None => format!("return SmeltFieldRead::Owned(smelt_view.{view_read}());"),
                    Some(ViewedMethod::Held(own)) => {
                        format!(
                            "let _ = smelt_view; return SmeltFieldRead::Owned({});",
                            own.delimited()
                        )
                    }
                    Some(ViewedMethod::Asked { method: own, .. }) => format!(
                        "return SmeltFieldRead::Owned(if smelt_view.{read}_is_method() {{ {} }} else {{ smelt_view.{view_read}() }});",
                        own.delimited()
                    ),
                },
                format!(
                    "let smelt_value = smelt_view.{view_read}(); return SmeltFieldWrite::converted(smelt_value, move |smelt_value| smelt_view.{view_write}(smelt_value));"
                ),
            )
        } else {
            (
                format!("let _ = smelt_view; {gap}"),
                format!("let _ = smelt_view; {gap}"),
            )
        };
        let (read_cell, write_cell) = kept
            .as_ref()
            .map_or(("self.0", "self.0"), |it| (&it.cells.0, &it.cells.1));
        let lent = if kept.as_ref().is_some_and(|it| it.is_fresh) {
            format!("SmeltFieldRead::Owned({read_cell}.borrow().{rust}.clone())")
        } else {
            format!(
                "SmeltFieldRead::Cell(::std::cell::Ref::map({read_cell}.borrow(), |smelt_inner| &smelt_inner.{rust}))"
            )
        };
        // The write ends what is kept, so it is not read first.
        let ended = kept.as_ref().map_or_else(String::new, |it| {
            format!(
                "smelt_stray_written(smelt_view.smelt_identity() as usize, {}); ",
                it.key
            )
        });
        inherent.push_str(&format!(
            "    #[allow(dead_code)]\n    fn {read}(&self) -> SmeltFieldRead<'_, {slot_ty}> {{ if let Some(smelt_view) = self.smelt_view() {{ {on_read} }} {lent} }}\n    #[allow(dead_code)]\n    fn {write}(&self) -> SmeltFieldWrite<'_, {slot_ty}> {{ if let Some(smelt_view) = self.smelt_view() {{ {ended}{on_write} }} SmeltFieldWrite::Cell(::std::cell::RefMut::map({write_cell}.borrow_mut(), |smelt_inner| &mut smelt_inner.{rust})) }}\n"
        ));
    }
    let mut out = String::new();
    out.push_str(&format!(
        "/// A `{name}` seen at other type arguments than its cell was built with: the same object, converted at each access.\n#[allow(dead_code)]\ntrait {view_trait}{} {{ {} }}\n",
        static_params(type_args),
        declared.join(" ")
    ));
    out.push_str(&format!(
        "/// The view of a `{name}` built at other arguments.\n#[allow(dead_code)]\nstruct {view}{view_params} {{ source: {name}{source_args}, root: ::std::rc::Rc<dyn ::std::any::Any>, _smelt_phantom: ::std::marker::PhantomData<({},)> }}\n",
        idents.join(", ")
    ));
    out.push_str(&format!(
        "impl{view_generics} {view_trait}{type_args} for {view}{view_params} {{ {} }}\n",
        implemented.join(" ")
    ));
    out.push_str(&format!(
        "impl{impl_generics} {name}{type_args} {{\n\
         {inherent}\
         \x20   /// Whether a placeholder can exist at this instantiation: one the program names with erased arguments. A constant once monomorphized, so every other instantiation skips the slot test.\n\
         \x20   #[allow(dead_code)]\n\
         \x20   #[inline]\n\
         \x20   fn smelt_may_view() -> bool {{ let smelt_self = ::std::any::TypeId::of::<Self>(); let _ = smelt_self; {may_view} }}\n\
         \x20   /// The converting view this handle stands for, when it is a placeholder.\n\
         \x20   #[allow(dead_code)]\n\
         \x20   #[inline]\n\
         \x20   fn smelt_view(&self) -> {} {{ if !Self::smelt_may_view() {{ return None; }} self.0.borrow().{VIEW_SLOT_FIELD}.clone() }}\n\
         \x20   /// Whether this handle is a placeholder for an object built at other arguments.\n\
         \x20   #[allow(dead_code)]\n\
         \x20   #[inline]\n\
         \x20   fn smelt_is_view(&self) -> bool {{ Self::smelt_may_view() && self.0.borrow().{VIEW_SLOT_FIELD}.is_some() }}\n\
         \x20   /// The object's identity: the cell it was built in.\n\
         \x20   #[allow(dead_code)]\n\
         \x20   fn smelt_identity(&self) -> *const () {{ match self.smelt_view() {{ Some(smelt_view) => smelt_view.smelt_identity(), None => ::std::rc::Rc::as_ptr(&self.0).cast::<()>() }} }}\n\
         \x20   /// This handle, which must be the object's own cell (an upcast of a placeholder has no record to view).\n\
         \x20   #[allow(dead_code)]\n\
         \x20   fn smelt_real(&self) -> &Self {{ if self.smelt_is_view() {{ {gap} }} self }}\n\
         \x20   /// This object as a `{name}{type_args}`: the same handle when it is (or the placeholder roots at) one at these arguments, else a placeholder over a converting view of it.\n\
         \x20   #[allow(dead_code)]\n\
         \x20   fn smelt_retarget{source_generics}(source: {name}{source_args}) -> Self {{ let smelt_any: ::std::rc::Rc<dyn ::std::any::Any> = ::std::rc::Rc::new(source.clone()); if let Some(smelt_same) = smelt_any.downcast_ref::<Self>() {{ return smelt_same.clone(); }} let smelt_root = source.smelt_view().map_or(smelt_any, |smelt_view| smelt_view.smelt_root()); if let Some(smelt_found) = smelt_root.downcast_ref::<Self>() {{ return smelt_found.clone(); }} if !Self::smelt_may_view() {{ {gap} }} let mut smelt_inner = {name}Inner::{type_args}::default(); smelt_inner.{VIEW_SLOT_FIELD} = Some(::std::rc::Rc::new({view}::{view_params} {{ source, root: smelt_root, _smelt_phantom: ::std::marker::PhantomData }})); {name}(::std::rc::Rc::new(::std::cell::RefCell::new(smelt_inner))) }}\n\
         }}\n",
        view_slot_type(name, type_args)
    ));
    out
}

/// The instantiations of widened `class` a placeholder can exist at: every
/// concrete one the program names whose handles may be views
/// ([`handle_may_be_view`]). A conversion into any other instantiation
/// finds the object's own cell or reports the gap; it never builds a view.
pub(crate) fn viewable_instantiations(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
) -> Result<Vec<String>, crate::EmitError> {
    let none = HashSet::new();
    let mut handles = Vec::new();
    for (ty, _) in viewable_types(mir, context, class) {
        let handle = crate::emitter::FunctionEmitter::rust_type_with_scoped_type_params(
            mir,
            context,
            ty,
            &crate::type_substitution::TypeSubstitution::lexical(&none),
        )?;
        if !handle.is_inferred() && !handles.iter().any(|known| known == handle.as_str()) {
            handles.push(handle.into_string());
        }
    }
    for handle in overrides::handed_instantiations(mir, context, class)? {
        if !handles.contains(&handle) {
            handles.push(handle);
        }
    }
    Ok(handles)
}

/// The concrete types of widened `class` whose handles may be views, with the type
/// arguments each carries.
fn viewable_types(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: Symbol,
) -> Vec<(TypeId, Vec<TypeId>)> {
    let named = (0..mir.types.all().len()).filter_map(|index| u32::try_from(index).ok());
    // The program names no type that an object is seen at only because a function erases
    // the type parameters its slot names.
    let crossed = context.structural_views().erased_instances();
    let types: BTreeSet<u32> = named.chain(crossed.map(|ty| ty.0)).collect();
    let mut found = Vec::new();
    for id in types.into_iter().map(TypeId) {
        let Some(Type::Class { name, args }) = mir.types.get(id) else {
            continue;
        };
        if *name != class {
            continue;
        }
        let carried = context
            .type_param_elision()
            .retain_carried(*name, args.clone());
        let mut params = HashSet::new();
        for arg in &carried {
            crate::generic_bindings::collect_type_param_occurrences(mir, *arg, &mut params);
        }
        if params.is_empty() && handle_may_be_view(mir, context, id) {
            found.push((id, carried));
        }
    }
    found
}

/// The bare parameter list `params` (`<A, B>`) with each parameter bounded by
/// `'static`; a list that already carries bounds is kept as it is.
pub(crate) fn static_params(params: &str) -> String {
    let inner = between_brackets(params);
    if inner.is_empty() || inner.contains(':') {
        return params.to_owned();
    }
    let bounded: Vec<String> = inner
        .split(',')
        .map(|param| format!("{}: 'static", param.trim()))
        .collect();
    format!("<{}>", bounded.join(", "))
}

/// The handle types widened `class`'s `SmeltFromUnknown` also takes back as
/// the same object, each with the expression retargeting the recovered
/// `smelt_subclass_origin`: every concrete instantiation of `class` or of a
/// subclass the program names (`Box<f64>`, `NumBox`). An erasure of a
/// `Box<f64>` read back as a `Box<unknown>` is the same box, not a copy.
///
/// `target` is the path of the handle type retargeted to (`Self` inside the
/// class's own impls).
pub(crate) fn instantiation_origins(
    mir: &Mir,
    context: &crate::emitter::EmitContext,
    class: &MirClass,
    target: &str,
) -> Result<Vec<crate::class_polymorphism::SubclassOrigin>, crate::EmitError> {
    let binder = crate::class_polymorphism::SUBCLASS_ORIGIN_BINDER;
    let none = HashSet::new();
    let mut seen = HashSet::new();
    let mut origins = Vec::new();
    for (index, ty) in mir.types.all().iter().enumerate() {
        let Type::Class { name, args } = ty else {
            continue;
        };
        let descends = *name == class.name
            || crate::class_polymorphism::polymorphic_ancestors(
                mir,
                context.polymorphic_classes(),
                *name,
            )
            .contains(&class.name);
        if !descends || !context.is_reference_class(*name) {
            continue;
        }
        let mut params = HashSet::new();
        for arg in args {
            crate::generic_bindings::collect_type_param_occurrences(mir, *arg, &mut params);
        }
        if !params.is_empty() {
            continue;
        }
        let Ok(id) = u32::try_from(index) else {
            continue;
        };
        let spelled = crate::emitter::FunctionEmitter::rust_type_with_scoped_type_params(
            mir,
            context,
            TypeId(id),
            &crate::type_substitution::TypeSubstitution::lexical(&none),
        )?;
        let is_inferred = spelled.is_inferred();
        let handle = spelled.into_string();
        if is_inferred || !seen.insert(handle.clone()) {
            continue;
        }
        let viewed = if *name == class.name {
            binder.to_owned()
        } else {
            crate::class_polymorphism::upcast_handle_expr(
                mir,
                context,
                *name,
                class.name,
                &RustExpr::bound(binder),
            )?
        };
        origins.push(crate::class_polymorphism::SubclassOrigin {
            handle,
            upcast: format!("{target}::smelt_retarget({viewed})"),
            is_checked: false,
        });
    }
    Ok(origins)
}

/// Whether a function of `record`, or of a record such a function gives, gives a list.
fn gives_a_list(mir: &Mir, record: Symbol) -> bool {
    given_records(mir, [record])
        .into_iter()
        .flat_map(|given| crate::view_retarget::handed_properties(mir, given))
        .filter_map(|(_, ty)| answer_type(mir, ty))
        .any(|answer| match mir.types.get(answer) {
            Some(Type::Optional(held, _)) => matches!(mir.types.get(*held), Some(Type::List(_))),
            given => matches!(given, Some(Type::List(_))),
        })
}

/// Whether a view of some widened class holds a list over the class's parameters,
/// which is linked to its source's.
pub(crate) fn program_views_lists(
    mir: &Mir,
    references: &HashSet<Symbol>,
    planned: &PlannedViews,
) -> bool {
    widened_classes(
        mir,
        references,
        &crate::generic_elision::compute(mir),
        planned,
    )
    .into_iter()
    .filter_map(|name| find_class(mir, name))
    .any(|class| {
        crate::classes::effective_class_fields(mir, class)
            .iter()
            .any(|field| {
                let mut mentioned = HashSet::new();
                crate::generic_bindings::collect_type_param_occurrences(
                    mir,
                    field.ty,
                    &mut mentioned,
                );
                !mentioned.is_empty()
                    && (matches!(mir.types.get(field.ty), Some(Type::List(_)))
                        || generic_record(mir, field.ty)
                            .is_some_and(|(record, _)| gives_a_list(mir, record)))
            })
    })
}
