//! Crate and module representation for HIR.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::body::{Body, HeldRead};
use crate::erasure::{ErasureReason, ErasureRecord};
use crate::ids::{BodyId, FileId, ItemId, ModuleId, Span, Symbol, id_index};
use crate::item::Item;
use crate::symbol::{OriginalNameTable, SymbolInterner};
use crate::ty::TypeInterner;

/// Symbol name used for console.log function.
pub const CONSOLE_LOG_SYMBOL: &str = "console_log";
/// Symbol name used for `console.error` and `console.warn`.
pub const CONSOLE_ERROR_SYMBOL: &str = "console_error";
/// [`CONSOLE_LOG_SYMBOL`] whose first argument may be a format string that
/// only the running program knows.
pub const CONSOLE_FORMAT_SYMBOL: &str = "console_format";
/// [`CONSOLE_ERROR_SYMBOL`] whose first argument may be such a format string.
pub const CONSOLE_ERROR_FORMAT_SYMBOL: &str = "console_error_format";
/// [`CONSOLE_FORMAT_SYMBOL`] whose one argument is the list of the arguments
/// (`console.log("a", ...rest)`).
pub const CONSOLE_SPREAD_SYMBOL: &str = "console_spread";
/// [`CONSOLE_ERROR_FORMAT_SYMBOL`] whose one argument is that list.
pub const CONSOLE_ERROR_SPREAD_SYMBOL: &str = "console_error_spread";
/// Internal exact stdout write builtin used for specialization replay.
pub const CONSOLE_WRITE_SYMBOL: &str = "console_write";
/// Internal exact stderr write builtin used for specialization replay.
pub const CONSOLE_ERROR_WRITE_SYMBOL: &str = "console_error_write";
/// Internal builtin throwing a builtin-class error through the panic channel.
///
/// Its arguments are the class name and the message. It serves a throw that
/// must not give its function an error channel (MIR `BuiltinFn::PanicThrow`).
pub const PANIC_THROW_SYMBOL: &str = "smelt_panic_throw";
/// Internal builtin giving the prototype object of a built-in a member.
///
/// Its arguments are the name of the built-in, that of the member, the member
/// and whether `for..in` lists it; it gives the member.
pub const ADD_PROTOTYPE_MEMBER_SYMBOL: &str = "smelt_add_prototype_member";
/// Internal builtin taking a member away from the prototype object of a
/// built-in, given both names.
pub const REMOVE_PROTOTYPE_MEMBER_SYMBOL: &str = "smelt_remove_prototype_member";
/// Internal builtin adding the members the prototypes of an object list to the
/// keys a `for..in` over it visits.
///
/// Its arguments are the keys and the object, or the name of the built-in whose
/// prototype it has.
pub const LISTED_PROTOTYPE_MEMBERS_SYMBOL: &str = "smelt_listed_prototype_members";
/// Synthesized private field name backing a class/interface index signature.
///
/// A class declaring `[key: string]: T` carries a real runtime
/// keyed store under this field so dynamic keyed writes round-trip. The
/// frontend synthesizes the field and codegen routes keyed access to it; the
/// name is shared here so both agree on the single store field identifier.
pub const CLASS_INDEX_STORE_FIELD: &str = "__smelt_index_store";

/// A crate containing all HIR data structures.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Crate {
    /// All modules in this crate.
    pub modules: Vec<Module>,
    /// All items (functions, classes, etc.) in this crate.
    pub items: Vec<Item>,
    /// All function/constant bodies in this crate.
    pub bodies: Vec<Body>,
    /// Type interner for managing interned types.
    pub types: TypeInterner,
    /// Symbol interner for managing interned strings.
    pub symbols: SymbolInterner,
    /// Table of original names before any transformations.
    pub names: OriginalNameTable,
    /// Every decision a frontend made to erase a value to `Type::Unknown`,
    /// with its reason and source span; see [`crate::erasure`].
    ///
    /// A side table rather than a field on the type: `Type::Unknown` is
    /// interned once, so the reason cannot live on the `TypeId`.
    #[serde(default)]
    pub erasures: Vec<ErasureRecord>,
    /// The object shapes only a type argument names, each the interface it
    /// would be if the program held a value of it (see
    /// [`TypeInterner::set_mentioning`]). They are not items: nothing defines
    /// them until a value has the type.
    #[serde(default)]
    pub mentioned_shapes: Vec<crate::Interface>,
    /// The unions of string literals the source declares values at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub literal_texts: crate::literal_texts::LiteralTextNotes,
    /// The record types whose lists the program asks to store as one array for each field.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub column_marks: crate::column_marks::ColumnMarks,
    /// Record fields that some object literal supplies through a `get`
    /// accessor, as `(record name, field name)`.
    ///
    /// JavaScript evaluates a getter on every read, so a hand port stores
    /// such a field as a closure and calls it where the field is read. HIR
    /// keeps the field's declared type (`readonly cachedValue: T`); the
    /// backend renders the storage as an accessor of `T` for exactly these
    /// fields, so plain data records keep plain fields. A literal that
    /// supplies one of these fields with a plain value is wrapped as a
    /// constant accessor.
    #[serde(default)]
    pub accessor_fields: Vec<(Symbol, Symbol)>,
    /// The type `record[key]` has for a key typed as the record's keys, as
    /// `(record type, read type)`: TypeScript's `S[keyof S]`, the join of the
    /// record's property read types.
    ///
    /// The backend renders such a read as a dispatch on the key over the
    /// record's fields, and injects each field into this type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyed_record_reads: Vec<(crate::TypeId, crate::TypeId)>,
    /// The records of those whose objects may own properties that the type does not
    /// declare. They are there for reads at a key that is an enum of names of the declared
    /// ones; a read at any other text asks the object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_keyed_records: Vec<Symbol>,
    /// Function items a frontend lowered from a source construct that is a
    /// CONSTRUCTOR in JavaScript (a plain `function` declaration or
    /// expression). Only these own a `prototype` object as a value; an arrow,
    /// a method, an async function and a generator have none, so
    /// `f.prototype?.constructor === f` tells them apart (date-fns'
    /// `isConstructor`).
    #[serde(default)]
    pub constructible_functions: Vec<ItemId>,
    /// Function items that only their own module can call: it exports them under
    /// no name. Every direct call of one is in the program, so its signature may
    /// follow from those calls. A function a frontend does not list may be called
    /// from outside.
    #[serde(default)]
    pub private_functions: Vec<ItemId>,
    /// The parameters of each method of a Python class. A call on a value of no
    /// static type binds its arguments to them when the program runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub python_methods: Vec<(ItemId, PyMethodParameters)>,
    /// The JavaScript `Function.prototype.name` of function items whose item
    /// symbol is not that name (a module-private `const f = () => ..` lifted to
    /// a crate-unique `f__module_<id>` item reports `"f"`).
    #[serde(default)]
    pub function_js_names: Vec<(ItemId, Symbol)>,
    /// The type parameters that a function value's signature lists as its own, by the
    /// symbols its body or a call's answer has for them ([`crate::own_params`]), each
    /// with its symbol in the signature.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_params: Vec<(Symbol, Symbol)>,
    /// The JavaScript name of each class declared by another one: the class
    /// `class Inner {}` bound by `const Outer = class Inner {}` reports
    /// `"Inner"`. Keyed by the class's symbol.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub class_js_names: Vec<(Symbol, String)>,
    /// The classes that stand for a built-in container as a base class, with the
    /// built-in's name (`Map`, `Set`): a class that extends one is an instance
    /// of the built-in too, and the class's first field holds its contents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub container_classes: Vec<(Symbol, String)>,
    /// How each test module's tests run; see [`TestPlan`].
    #[serde(default)]
    pub test_plans: Vec<TestPlan>,
    /// The instances of generic declarations; see [`crate::instances`].
    #[serde(default, skip_serializing_if = "crate::instances::Instances::is_empty")]
    pub instances: crate::instances::Instances,
    /// The records the compiler made while it lowered a body that may not have
    /// been kept. The program has one only where something else mentions it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tried_records: Vec<ItemId>,
}

/// The parameters of a method of a Python class, as a call binds them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PyMethodParameters {
    /// Their names, and how a call may pass them.
    pub shape: crate::PyCallShape,
    /// Of each one in [`crate::PyCallShape::parameters`], whether its default is
    /// `None`: the call that leaves it out then passes what one that gives
    /// `None` passes.
    pub none_by_default: Vec<bool>,
}

/// How one test module's tests run, in vitest's file model.
///
/// Vitest evaluates a test file ONCE: its top-level statements run, every
/// `describe` body runs and registers its tests and hooks, and then the tests
/// run one after another in source order, in that single module instance. So
/// a module binding one test writes is what the next test reads, a
/// `beforeAll` runs once before the first test of its `describe` and an
/// `afterAll` once after the last. The plan records what the backend needs to
/// reproduce that: the module body to evaluate first, the `describe` scopes
/// with their once-per-scope hooks, and each test's scope. Tests and hooks are
/// named by the [`BodyId`] of the function the frontend lowered them to.
///
/// A test function no plan lists (a Python `def test_...`) runs in the file
/// scope of its module's implicit plan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestPlan {
    /// The module body evaluated once before the module's first test, when the
    /// module has one.
    pub module_body: Option<BodyId>,
    /// The bodies of the modules the file imports, directly or through other
    /// modules, in the order they evaluate (a module's imports before it).
    /// Node evaluates them before the file's own body, so the plan runs them
    /// first, each once.
    #[serde(default)]
    pub import_bodies: Vec<BodyId>,
    /// The `describe` scopes; scope 0 is the file itself, and every other
    /// scope's parent precedes it.
    pub scopes: Vec<TestScope>,
    /// The tests, in source order.
    pub tests: Vec<PlannedTest>,
}

/// One `describe` scope of a [`TestPlan`] (or the file, scope 0).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestScope {
    /// The enclosing scope (the file scope is its own parent).
    pub parent: u32,
    /// `beforeAll` hooks, run in order before the scope's first test runs.
    pub before_all: Vec<BodyId>,
    /// `afterAll` hooks, in registration order; they run after the scope's
    /// last test, last registered first (vitest's `stack` hook order).
    pub after_all: Vec<BodyId>,
    /// `afterEach` hooks, in registration order; they run after each test of
    /// the scope and its inner scopes, innermost scope first and last
    /// registered first, whether the test passed or failed.
    #[serde(default)]
    pub after_each: Vec<BodyId>,
    /// The scope's collection step: what vitest runs once when it calls the
    /// `describe` callback while collecting the file, before any test runs
    /// (the scope's shared bindings and its side-effect statements). The
    /// runner calls every scope's step after the module body, in scope order:
    /// vitest collects a file's `describe` bodies depth first, each body
    /// before the scopes it nests, which is the order scopes are numbered in.
    #[serde(default)]
    pub collect: Option<BodyId>,
}

/// One test of a [`TestPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedTest {
    /// The test function's body.
    pub body: BodyId,
    /// The innermost `describe` scope the test belongs to.
    pub scope: u32,
}

impl Crate {
    /// This crate with the questions that only the declared type of a property or an entry
    /// answered ([`crate::Body::note_typed_answer`]) put to the value it holds, where that
    /// can be another: `kept` says so by the type of the object and the property,
    /// `mixed` by the type of the container. `None` where it changes nothing.
    #[must_use]
    pub fn asking_values(
        &self,
        kept: &dyn Fn(crate::TypeId, Symbol) -> bool,
        mixed: &dyn Fn(crate::TypeId) -> bool,
    ) -> Option<Self> {
        let is_kept = |body: &Body, value| {
            body.handed_reads(value).any(|read| match read {
                HeldRead::Property(receiver, field) => body
                    .expression(receiver)
                    .is_some_and(|object| kept(object.ty, field)),
                HeldRead::Entry(container) => body
                    .expression(container)
                    .is_some_and(|object| mixed(object.ty)),
            })
        };
        let mut asked = Vec::new();
        for (index, body) in self.bodies.iter().enumerate() {
            let answers: Vec<_> = body
                .typed_answers()
                .filter(|(_, own)| own.values().any(|value| is_kept(body, value)))
                .map(|(answer, _)| answer)
                .collect();
            if !answers.is_empty() {
                asked.push((index, answers));
            }
        }
        if asked.is_empty() {
            return None;
        }
        let mut asking = self.clone();
        for (body, answers) in asked {
            if let Some(own) = asking.bodies.get_mut(body) {
                own.ask_values(&answers, &mut asking.types);
            }
        }
        Some(asking)
    }

    /// The records some `Object.keys`, `values` or `entries` lists by the properties their
    /// type declares, each read as written. An object of one must own just those.
    #[must_use]
    pub fn listed_records(&self) -> BTreeSet<Symbol> {
        let listings = self.bodies.iter().flat_map(Body::listings);
        listings.map(|(_, listing)| listing.record).collect()
    }

    /// Makes each list of an object of a record named in `open` ask the object. Answers
    /// whether it did: where one lists values, their type is another one then, and nothing
    /// is changed.
    pub fn ask_listed_names(&mut self, open: &BTreeSet<String>) -> bool {
        let mut asked = Vec::new();
        for (index, body) in self.bodies.iter().enumerate() {
            for (list, listing) in body.listings() {
                let record = self.symbols.get(listing.record);
                if !record.is_some_and(|name| open.contains(name)) {
                    continue;
                }
                let (true, Some(own)) = (listing.lists_names(), body.expression(list)) else {
                    return false;
                };
                asked.push((index, list, own.span));
            }
        }
        for (index, list, span) in asked {
            let reason = ErasureReason::UntypedBuiltin;
            self.erasures.push(ErasureRecord::new(reason, span, ""));
            if let Some(body) = self.bodies.get_mut(index) {
                body.ask_names(list, &mut self.types);
            }
        }
        true
    }

    /// Creates a new empty crate.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `object[key]`, read as a `read`, is the read of the field that the key names:
    /// the record `object` is read at the names of its fields, and `read` is the type of all
    /// of them or of some.
    #[must_use]
    pub fn reads_a_named_field(&self, object: crate::TypeId, read: crate::TypeId) -> bool {
        let arms = |ty: &crate::TypeId| {
            let present = crate::type_normalize::peel_optional(&self.types, *ty).0;
            match self.types.get(present) {
                Some(crate::Type::Union(arms)) => arms.clone(),
                _ => vec![present],
            }
        };
        let of_object = |entry: &&(_, crate::TypeId)| entry.0 == object;
        let mut reads = self.keyed_record_reads.iter().filter(of_object);
        reads.any(|(_, whole)| {
            let known = arms(whole);
            *whole == read || arms(&read).iter().all(|arm| known.contains(arm))
        })
    }

    /// Adds a module to the crate and returns its ID.
    pub fn push_module(&mut self, module: Module) -> ModuleId {
        let id = ModuleId(id_index(self.modules.len()));
        self.modules.push(Module { id, ..module });
        id
    }

    /// Adds an item to the crate and returns its ID.
    pub fn push_item(&mut self, item: Item) -> ItemId {
        let id = ItemId(id_index(self.items.len()));
        self.items.push(item);
        id
    }

    /// Ask the registry for the instance `key`, on behalf of the body lowered
    /// for `asked_by` ([`Instances::request`]).
    ///
    /// [`Instances::request`]: crate::instances::Instances::request
    pub fn request_instance(
        &mut self,
        key: crate::instances::InstanceKey,
        asked_by: Option<crate::instances::InstanceId>,
    ) -> crate::instances::InstanceId {
        let (items, shapes, symbols) = (&self.items, &self.mentioned_shapes, &self.symbols);
        let shape = |name: Symbol| {
            if symbols.origin(name) != crate::SymbolOrigin::Synthesized {
                return None;
            }
            items
                .iter()
                .filter_map(|item| {
                    if let Item::Interface(interface) = item {
                        Some(interface)
                    } else {
                        None
                    }
                })
                .chain(shapes)
                .find(|interface| interface.name == name)
                .map(|interface| {
                    interface
                        .fields
                        .iter()
                        .map(|field| (field.name, field.ty))
                        .collect()
                })
        };
        self.instances.request((&self.types, &shape), key, asked_by)
    }

    /// Adds an interface item, or replaces the one already lowered from the
    /// same declaration, and returns its ID.
    ///
    /// One source declaration is one item. A frontend lowers the same
    /// interface declaration more than once (predeclaration passes, then the
    /// module's own lowering; a type alias resolved again from another site),
    /// and each later lowering sees more of the crate, so it REPLACES the
    /// earlier item. The declaration
    /// is identified by name and span; a same-named interface at another span
    /// (interface merging, a `.d.ts` then its `.ts`) is a separate item.
    /// Appending instead left several interfaces of one name, which MIR
    /// rejects; radash's `DebounceFunction`, remeda's
    /// `LazyFunction`).
    pub fn upsert_interface(&mut self, interface: crate::Interface) -> ItemId {
        let earlier = self.items.iter().position(|existing| {
            matches!(existing, Item::Interface(other)
                if other.name == interface.name && other.span == interface.span)
        });
        if let Some(position) = earlier
            && let Some(slot) = self.items.get_mut(position)
        {
            *slot = Item::Interface(interface);
            return ItemId(id_index(position));
        }
        self.push_item(Item::Interface(interface))
    }

    /// Adds a body to the crate and returns its ID.
    pub fn push_body(&mut self, mut body: Body) -> BodyId {
        let id = BodyId(id_index(self.bodies.len()));
        body.id = id;
        self.bodies.push(body);
        id
    }

    /// Whether anything in the crate can create a promise: an async body, an
    /// async runtime operation, or a value of future type.
    fn can_create_promise(&self) -> bool {
        self.bodies.iter().any(|body| {
            body.async_state_machine().is_some()
                || body.exprs.iter().any(|expr| {
                    matches!(expr.kind, crate::ExprKind::AsyncOp { .. })
                        || matches!(self.types.get(expr.ty), Some(crate::Type::Future(_)))
                })
        })
    }

    /// Makes the last TypeScript module body the program runs drain the event
    /// loop at exit whenever the crate can create a promise at all.
    ///
    /// Node always finishes its job queue before exiting, so a promise
    /// continuation registered anywhere runs. Each frontend makes a module body
    /// async (with [`crate::AsyncOp::ExitDrain`] appended) when its own scan of
    /// that body sees event-loop work, but such a scan only sees STATIC types:
    /// a promise reached through an erased value (`host.later().then(cb)` on
    /// `host: any`, an async method of an `any` object literal, an async class
    /// method behind an erased receiver) is an `unknown` at every expression of
    /// the module body, so `main` stayed synchronous and `cb` never ran. Whether
    /// such a promise exists at run time is decided by the whole program: none
    /// can unless something in the crate is async or makes a promise. When
    /// something is, the module body that runs last gets the drain; when
    /// nothing is, `main` stays the plain synchronous function it was.
    ///
    /// Python is excluded on purpose: a coroutine nobody awaits never runs
    /// there, so a drain at exit would run code Python itself never runs.
    pub fn drain_promises_at_exit(&mut self) {
        for index in 0..self.modules.len() {
            if self
                .modules
                .get(index)
                .is_some_and(|module| module.run_order.is_none() && module.on_demand.is_some())
            {
                self.remove_exit_drain(index);
            }
        }
        let Some(last) = self
            .modules
            .iter()
            .enumerate()
            .filter(|(_, module)| module.body.is_some())
            .filter_map(|(index, module)| module.run_order.map(|order| (order, index)))
            .max()
            .map(|(_, index)| index)
        else {
            return;
        };
        self.drain_once_at_exit(last);
        let Some(module) = self.modules.get(last) else {
            return;
        };
        if module.is_async || module.source.language != Language::TypeScript {
            return;
        }
        let Some(body_id) = module.body else {
            return;
        };
        if !self.can_create_promise() {
            return;
        }
        let none_ty = self.types.intern(crate::Type::UNDEFINED);
        let future_ty = self.types.intern(crate::Type::Future(none_ty));
        let Some(body) = usize::try_from(body_id.0)
            .ok()
            .and_then(|index| self.bodies.get_mut(index))
        else {
            return;
        };
        let Some(span) = usize::try_from(body.root.0)
            .ok()
            .and_then(|index| body.blocks.get(index))
            .map(|block| block.span)
        else {
            return;
        };
        let drain = body.push_expr(crate::Expr {
            kind: crate::ExprKind::AsyncOp {
                op: crate::AsyncOp::ExitDrain,
                args: Vec::new(),
            },
            ty: future_ty,
            span,
        });
        let awaited = body.push_expr(crate::Expr {
            kind: crate::ExprKind::Await(drain),
            ty: none_ty,
            span,
        });
        body.push_stmt(crate::Stmt::Expr(awaited));
        body.finish_async();
        if let Some(module) = self.modules.get_mut(last) {
            module.is_async = true;
        }
    }

    /// Takes the exit drain out of the module bodies that run before `last`.
    ///
    /// A frontend gives every module body that starts event-loop work a drain
    /// of its own, as it does not know which body the program ends with. The
    /// loop is drained once, after the whole module graph is evaluated: an
    /// imported module that only starts a promise (`load().then(use)`) runs to
    /// its end like any other, and its callbacks run after the entry's body. A
    /// body that awaits on its own keeps its suspension, and stays async.
    fn drain_once_at_exit(&mut self, last: usize) {
        for index in 0..self.modules.len() {
            if index != last
                && self
                    .modules
                    .get(index)
                    .is_some_and(|module| module.run_order.is_some())
            {
                self.remove_exit_drain(index);
            }
        }
    }

    /// Takes the exit drain out of the body of the module at `index`, whose
    /// end is not the program's.
    fn remove_exit_drain(&mut self, index: usize) {
        let Some(module) = self.modules.get_mut(index) else {
            return;
        };
        if !module.is_async || module.source.language != Language::TypeScript {
            return;
        }
        let body = module
            .body
            .and_then(|id| usize::try_from(id.0).ok())
            .and_then(|id| self.bodies.get_mut(id));
        if body.is_some_and(Body::remove_exit_drain) {
            module.is_async = false;
        }
    }
}

/// A module in a crate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Module {
    /// The module ID.
    pub id: ModuleId,
    /// The module name.
    pub name: String,
    /// Source file information.
    pub source: SourceFile,
    /// Imports in this module.
    pub imports: Vec<Import>,
    /// Item IDs defined in this module.
    pub items: Vec<ItemId>,
    /// Items of other modules this module exports under a name of its own
    /// (`export { twice } from "./impl"`, a Python package's
    /// `from .impl import twice`), in source order: the module's public
    /// surface beyond [`Self::items`], which a declaration stub of it lists.
    #[serde(default)]
    pub reexports: Vec<(Symbol, ItemId)>,
    /// Optional module-level body.
    pub body: Option<BodyId>,
    /// Whether the module body needs the async runtime.
    ///
    /// True when top-level code awaits, or when it starts work the event loop
    /// has to finish before the program exits (a floating promise, a timer).
    /// The module body becomes the emitted `main`, so this is what makes that
    /// `main` an `async fn` with a drain at the end rather than a synchronous
    /// function that returns while work is still queued.
    pub is_async: bool,
    /// Where this module's body runs when the program starts, or `None` when
    /// it does not run (a test module, a module no entry reaches).
    ///
    /// A JavaScript or Python program evaluates its module graph once,
    /// dependencies before the modules that import them, its entries in the
    /// order the manifest lists them: each module body runs exactly once, at
    /// its position in that order. The transpiler numbers the modules so
    /// (`crate::lowering`'s `module_run_order`) and the backend runs the bodies
    /// in that order from `main`.
    #[serde(default)]
    pub run_order: Option<u32>,
    /// The files of the modules this one imports, in source order, when code can
    /// ask for this module while the program runs (`import("./m")`), directly
    /// or through one that imports it. `None` when only start-up evaluates it.
    ///
    /// Such a module is evaluated once, by whoever asks first, start-up
    /// included ([`crate::AsyncOp::ImportModule`]).
    #[serde(default)]
    pub on_demand: Option<Vec<FileId>>,
}

impl Module {
    /// Creates a new module with the given name and source file.
    #[must_use]
    pub fn new(name: impl Into<String>, source: SourceFile) -> Self {
        Self {
            id: ModuleId(u32::MAX),
            name: name.into(),
            source,
            is_async: false,
            run_order: None,
            on_demand: None,
            imports: Vec::new(),
            items: Vec::new(),
            reexports: Vec::new(),
            body: None,
        }
    }
}

/// Source file information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceFile {
    /// The file path.
    pub path: String,
    /// The programming language of the source file.
    pub language: Language,
    /// The file this module was lowered from.
    ///
    /// Every [`crate::Span`] carries the same `FileId`, so this is what lets a
    /// later pass recover the SOURCE LANGUAGE of an arbitrary expression: build
    /// a `FileId -> Language` table from the crate's modules and look the span
    /// up in it. One crate can mix TypeScript and Python modules (the frontend
    /// is chosen per file), so the language is not a crate-wide property and
    /// cannot be recovered any other way once HIR is flattened.
    pub file: FileId,
}

/// Programming language for a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// TypeScript source file.
    TypeScript,
    /// Python source file.
    Python,
}

/// An import statement in a module.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Import {
    /// The module being imported from.
    pub module: String,
    /// The name being imported.
    pub name: Symbol,
    /// Optional alias for the imported name.
    pub alias: Option<Symbol>,
    /// Source location of the import.
    pub span: Span,
}

#[cfg(test)]
mod tests {
    //! One interface declaration is one item (audit C12).

    use crate::{Crate, FileId, Interface, Item, Span, Symbol};

    /// An empty interface `name` declared at `start`.
    fn interface(name: u32, start: u32) -> Interface {
        Interface {
            name: Symbol(name),
            span: Span::new(FileId(0), start, start + 1),
            type_params: Vec::new(),
            extends: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            index: None,
            decode_facts: Vec::new(),
        }
    }

    /// The same declaration lowered again replaces its item; a same-named
    /// interface at another span is a separate item.
    #[test]
    fn an_interface_lowered_twice_is_one_item() {
        let mut krate = Crate::new();
        let first = krate.upsert_interface(interface(1, 10));
        let again = krate.upsert_interface(interface(1, 10));
        assert_eq!(first, again);
        assert_eq!(krate.items.len(), 1);
        let merged = krate.upsert_interface(interface(1, 99));
        assert_ne!(merged, first);
        assert_eq!(
            krate
                .items
                .iter()
                .filter(|item| matches!(item, Item::Interface(_)))
                .count(),
            2
        );
    }
}
