// Python class variables: class-body `NAME = <literal>` bindings.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A class variable is an attribute of the class object. `A.count` reads it,
// `A.count += 1` rebinds the one value every instance sees, and
// `self.count` / `obj.count` read it as long as the instance has no attribute
// of its own by that name (CPython looks the instance dict up first, then the
// class and its bases).
//
// Representation (the type is always the literal's: `int`, `float`, `str`,
// `bool`):
//
// * A class variable the program never stores to through its class is a
//   constant: `StaticField::value` is its literal and every read folds it.
// * One the module stores to (`A.count = v`, `A.count += v`, or `cls.count`
//   in a classmethod) is live storage: an `Item::MutableGlobal` named in
//   `StaticField::storage`, read with `GlobalGet` and written with
//   `GlobalSet`, exactly as a TypeScript mutable static.
//
// Which ones are stored to is decided before any class is lowered, by a scan
// of the whole module (`ClassAttributeStores`), so a method lowered before a
// later write still reads the live value. The same scan records the module's
// class hierarchy, which `type(x).__name__` reads (`lowering/type_name.rs`).
//
// Instance shadowing: `self.count = v` at the top level of `__init__`
// declares an instance attribute (`implicit_constructor_fields`, which takes
// the class variable's type when the value's own type is not knowable
// up front), and reads through an instance then see the instance attribute,
// as in CPython. A store through an instance outside that declaration, and a
// store through a subclass (`B.count = v`, which in CPython gives `B` its own
// attribute shadowing the inherited one), are refused with a diagnostic
// rather than lowered to a write of the shared value.

/// The name by which a program entered in the directory `root` imports the
/// module at `path`: `shop.base` for `shop/base.py`, `shop` for
/// `shop/__init__.py`. `None` for a module outside `root`.
#[must_use]
pub fn imported_module_name(root: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(root).ok()?.with_extension("");
    let mut parts = inside.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>();
    if parts.last().is_some_and(|last| last == "__init__") {
        parts.pop();
    }
    (!parts.is_empty()).then(|| parts.join("."))
}

/// What the classes of a program and the stores to their attributes say, read
/// off the source before any module is lowered: whether a class attribute has
/// one value is a question about every module.
#[derive(Debug, Default)]
pub struct ProgramClasses {
    /// `(receiver, attribute)` for every attribute store whose receiver is a
    /// name; one through `cls` is under the enclosing class's name.
    stores: HashSet<(String, String)>,
    /// `(class, attribute)` for every attribute store through the `self` of a
    /// method of `class`, a qualified name.
    own_stores: HashSet<(String, String)>,
    /// Each class, by qualified name (`Outer.Inner`), with what its source says.
    sketches: std::collections::BTreeMap<String, ClassSketch>,
    /// The names of the program's `@contextmanager` functions.
    context_managers: HashSet<String>,
    /// `(receiver, method)` for every method call: the receiver when it is a
    /// name, else nothing.
    calls: HashSet<(String, String)>,
    /// The `TypedDict`s of the program.
    typed_dicts: std::rc::Rc<TypedDicts>,
    /// Whether the program calls function values with unpacked arguments.
    held_calls: HeldCallNames,
    /// What the program puts in the containers that are attributes.
    attribute_puts: AttributePuts,
    /// Whether the program names an `__eq__` (`super().__eq__(other)`) rather
    /// than only writing `==`.
    names_equality: bool,
    /// Whether the program reads the `__context__` of an exception.
    names_context: bool,
    /// How the program may read the arguments of an exception.
    argument_reads: ExceptionArgumentReads,
    /// The name by which the program imports each module, by its path.
    module_names: std::collections::BTreeMap<String, String>,
    /// The methods that may answer `NotImplemented`, each with its class.
    declining: std::collections::BTreeSet<(String, String)>,
    /// What each module's decorators may name.
    decorators: ProgramDecorators,
    /// The names of classes that several modules declare.
    distinct: crate::distinct_classes::DistinctClasses,
    /// The annotations that keep the object put in their slot.
    kept_members: crate::kept_members::KeptMembers,
    /// The types `ty` finds in each module, with the module's path and source.
    types: Vec<(String, String, crate::ty_resolve::ResolvedTypes)>,
    /// How the classes are related, worked out when first asked.
    hierarchy: std::cell::OnceCell<ClassHierarchy>,
    /// The answer of [`Self::method_init_classes`].
    method_init: std::cell::OnceCell<HashSet<String>>,
    /// The answer of [`Self::is_asked_of_protocols`] for each attribute.
    asked_of_protocols: std::cell::OnceCell<HashSet<String>>,
    /// The answers of [`Self::may_be_unset`] so far, by class and attribute.
    unset: std::cell::RefCell<HashMap<(String, String), bool>>,
    /// The answers of [`Self::equality_family`] so far, by class.
    families: std::cell::RefCell<HashMap<String, Option<std::rc::Rc<EqualityFamily>>>>,
    /// What each dataclass lowered so far declares itself, by its class.
    dataclass_members: std::cell::RefCell<HashMap<Symbol, Vec<DataclassMember>>>,
    /// The fields each dataclass declares, for the orders they give it.
    dataclass_fields: DataclassFields,
    /// The modules lowered so far, and what the names of each mean in it.
    modules: std::cell::RefCell<Vec<WrittenModule>>,
    /// The bodies that wait for a module lowered later.
    waiting: std::cell::RefCell<Vec<WaitingBodies>>,
    /// The errors of those that did not lower.
    waiting_errors: std::cell::RefCell<Vec<SmeltError>>,
    /// The names of the copies of functions the program has.
    copies: std::cell::RefCell<HashSet<String>>,
    /// The copy lowered for each instance (`smelt_hir::instances`).
    made_copies: std::cell::RefCell<HashMap<InstanceId, MadeCopy>>,
    /// How a call of a value of each type that a protocol describes binds its
    /// arguments.
    described_callables: std::cell::RefCell<HashMap<TypeId, Vec<LocalCallback>>>,
    /// How a call of each function lowered so far binds its arguments.
    call_shapes: std::cell::RefCell<HashMap<ItemId, CallShape>>,
}

impl ProgramClasses {
    /// Read the Python modules `modules` of the program in `project`, each its path and
    /// its source, and the types `ty` finds in them. One that does not parse is
    /// skipped: its own lowering reports the error.
    #[must_use]
    pub fn read(modules: Vec<(String, String)>, project: &Path) -> Self {
        let mut program = Self::default();
        let mut parsed = modules.iter().map(|(_, source)| ruff_python_parser::parse_module(source).ok().map(ruff_python_parser::Parsed::into_syntax)).collect::<Vec<_>>();
        for module in parsed.iter_mut().flatten() {
            crate::second_names::resolve(&mut module.body);
        }
        let mut typed_dicts = TypedDicts::read(parsed.iter().flatten());
        let found = crate::ty_resolve::ResolvedTypes::of_program(&modules, project);
        for (module, types) in parsed.iter().zip(&found).filter_map(|(module, types)| Some((module.as_ref()?, types))) {
            typed_dicts.read_displays(module, types);
        }
        program.types = modules.into_iter().zip(found).map(|((path, source), types)| (path, source, types)).collect();
        program.typed_dicts = std::rc::Rc::new(typed_dicts);
        for written in parsed.iter().flatten() {
            ruff_python_ast::visitor::Visitor::visit_body(&mut program.dataclass_fields, &written.body);
        }
        for written in parsed.iter().flatten() {
            let structured = program.typed_dicts.written(written);
            let classes = structured.as_ref().unwrap_or(written);
            let aliased = with_methods_written(classes, &program.dataclass_fields);
            let module = aliased.as_ref().unwrap_or(classes);
            program.add(ClassAttributeStores::of(module));
            program.held_calls.read(module);
        }
        for (place, written) in parsed.iter().enumerate() {
            if let (Some(module), Some((.., types))) = (written, program.types.get(place)) {
                program.attribute_puts.read(place, module, types);
            }
        }
        program.add_copied_stores();
        program.read_base_initializers();
        program.mark_declining_methods();
        program
    }

    /// Whether the program declares the class `name`, a qualified name.
    fn declares(&self, name: &str) -> bool {
        self.sketches.contains_key(name)
    }

    /// The same program, whose module at each path is imported by the name
    /// beside it (see [`imported_module_name`]).
    #[must_use]
    pub fn with_module_names(mut self, names: impl IntoIterator<Item = (String, String)>) -> Self {
        self.module_names = names.into_iter().collect();
        self
    }

    /// The same program, read from the texts of `distinct`.
    #[must_use]
    pub fn with_distinct_classes(mut self, distinct: crate::distinct_classes::DistinctClasses) -> Self {
        self.distinct = distinct;
        self
    }

    /// The names of the classes that several modules declare.
    #[must_use]
    pub const fn distinct_classes(&self) -> &crate::distinct_classes::DistinctClasses {
        &self.distinct
    }

    /// The types of the module at `path`, when they were found in `source`.
    pub(crate) fn types_of(&self, path: &str, source: &str) -> Option<crate::ty_resolve::ResolvedTypes> {
        self.types.iter().find(|(known, text, _)| known == path && text == source).map(|(_, _, types)| types.clone())
    }

    /// The same program, with what the slots of `modules`, each its path and its
    /// source, keep (`kept_members.rs`). No container keeps the classes `left_out`.
    #[must_use]
    pub fn with_kept_members(mut self, modules: &[(String, String)], left_out: &std::collections::BTreeSet<String>) -> Self {
        let texts = modules.iter().map(|(path, source)| (path.as_str(), source.as_str()));
        self.kept_members = crate::kept_members::KeptMembers::read(texts, left_out);
        self
    }

    /// The classes whose instances some container keeps beside the type it is declared
    /// with.
    #[must_use]
    pub const fn classes_in_containers(&self) -> &std::collections::BTreeSet<String> {
        self.kept_members.contained()
    }

    /// The same program, with what its decorators may name.
    #[must_use]
    pub fn with_decorators(mut self, decorators: ProgramDecorators) -> Self {
        self.decorators = decorators;
        self
    }

    /// Add what one module says.
    fn add(&mut self, module: ClassAttributeStores) {
        self.stores.extend(module.stores);
        self.own_stores.extend(module.own_stores);
        self.sketches.extend(module.sketches);
        self.context_managers.extend(module.context_managers);
        self.names_equality |= module.names_equality;
        self.names_context |= module.names_context;
        self.argument_reads.add(module.argument_reads);
        self.calls.extend(module.calls);
    }
}

/// What one module stores to `<name>.<attr>`, collected before lowering.
#[derive(Default)]
struct ClassAttributeStores {
    /// The names the module's imports give to others' (`import .. as`).
    aliases: HashMap<String, String>,
    /// `(receiver, attribute)` for every attribute store target whose
    /// receiver is a bare name; a store through `cls` is recorded under the
    /// enclosing class's name.
    stores: HashSet<(String, String)>,
    /// `(class, attribute)` for every store through a method's `self`, the
    /// class by its qualified name.
    own_stores: HashSet<(String, String)>,
    /// Each class of the module, by name, with the names of its bases, in
    /// source order.
    class_bases: Vec<(String, Vec<String>)>,
    /// Each class of the module, by qualified name, with what its source says.
    sketches: std::collections::BTreeMap<String, ClassSketch>,
    /// The names of its `@contextmanager` functions.
    context_managers: HashSet<String>,
    /// `(receiver, method)` for every method call, as in [`ProgramClasses`].
    calls: HashSet<(String, String)>,
    /// Whether it reads an attribute `__eq__`.
    names_equality: bool,
    /// Whether it reads an attribute `__context__`.
    names_context: bool,
    /// As in [`ProgramClasses`].
    argument_reads: ExceptionArgumentReads,
    /// The enclosing class names while walking, innermost last.
    classes: Vec<String>,
}

impl ClassAttributeStores {
    /// Read `module`.
    fn of(module: &ModModule) -> Self {
        let mut stores = Self::default();
        for stmt in &module.body {
            ruff_python_ast::visitor::Visitor::visit_stmt(&mut stores, stmt);
        }
        stores
    }

    /// The name of the class the base expression `base` denotes.
    fn base_name(&self, base: &Expr) -> Option<String> {
        match base {
            Expr::Name(name) => Some(self.original_name(name.id.as_str())),
            Expr::Attribute(attribute) => Some(attribute.attr.to_string()),
            Expr::Subscript(subscript) => self.base_name(&subscript.value),
            _ => None,
        }
    }

    /// The class the module calls `name`, by the name its own module gives it.
    fn original_name(&self, name: &str) -> String {
        self.aliases.get(name).map_or_else(|| name.to_owned(), Clone::clone)
    }

    /// Record the attribute stores in one assignment target.
    fn record_target(&mut self, target: &Expr) {
        match target {
            Expr::Attribute(attribute) => {
                if let Expr::Name(receiver_name) = attribute.value.as_ref() {
                    if receiver_name.id.as_str() == "self" && !self.classes.is_empty() {
                        self.own_stores.insert((self.classes.join("."), attribute.attr.to_string()));
                        return;
                    }
                    let owner = match receiver_name.id.as_str() {
                        "cls" => self.classes.last().cloned(),
                        name => Some(self.original_name(name)),
                    };
                    if let Some(owner_name) = owner {
                        self.stores.insert((owner_name, attribute.attr.as_str().to_owned()));
                    }
                } else if let Expr::Attribute(member) = attribute.value.as_ref() {
                    // `settings.Config.debug = True`, or `self.a.b = 1`.
                    self.stores.insert((member.attr.as_str().to_owned(), attribute.attr.as_str().to_owned()));
                } else {
                    // `shapes[0].side = 1.0`: whatever it is, not a class.
                    self.stores.insert((String::new(), attribute.attr.to_string()));
                }
            }
            Expr::Tuple(tuple) => tuple.elts.iter().for_each(|elt| self.record_target(elt)),
            Expr::List(list) => list.elts.iter().for_each(|elt| self.record_target(elt)),
            Expr::Starred(starred) => self.record_target(&starred.value),
            _ => {}
        }
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for ClassAttributeStores {
    fn visit_expr(&mut self, expr: &'a Expr) {
        self.names_equality |= matches!(expr, Expr::Attribute(attribute) if attribute.attr.as_str() == "__eq__");
        self.names_context |= matches!(expr, Expr::Attribute(attribute) if attribute.attr.as_str() == "__context__");
        self.argument_reads.read(expr);
        if let Expr::Call(call) = expr
            && let Expr::Attribute(attribute) = call.func.as_ref()
        {
            let receiver = expr_simple_name(&attribute.value).map_or_default(|name| self.original_name(name));
            self.calls.insert((receiver, attribute.attr.to_string()));
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }

    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::ClassDef(class) => {
                let mut named_bases = Vec::new();
                for base_expr in class.bases() {
                    if let Expr::Name(base_name) = base_expr {
                        named_bases.push(base_name.id.as_str().to_owned());
                    }
                }
                self.class_bases.push((class.name.as_str().to_owned(), named_bases));
                let mut sketch = ClassSketch::of(class);
                sketch.bases = class.bases().iter().filter_map(|base| self.base_name(base)).collect();
                if let Some(OwnHash::Of { class: owner, .. }) = &mut sketch.hash {
                    *owner = self.original_name(owner);
                }
                self.classes.push(class.name.as_str().to_owned());
                self.sketches.insert(self.classes.join("."), sketch);
                ruff_python_ast::visitor::walk_stmt(self, stmt);
                self.classes.pop();
                return;
            }
            Stmt::FunctionDef(function) if is_decorated_with(&function.decorator_list, "contextmanager") => {
                self.context_managers.insert(function.name.to_string());
            }
            Stmt::ImportFrom(import) => {
                let renamed = import.names.iter().filter_map(|alias| Some((alias.asname.as_ref()?.to_string(), alias.name.to_string())));
                self.aliases.extend(renamed);
            }
            Stmt::Assign(assign) => assign.targets.iter().for_each(|target| self.record_target(target)),
            Stmt::AugAssign(aug) => self.record_target(&aug.target),
            Stmt::AnnAssign(ann) => self.record_target(&ann.target),
            Stmt::Delete(delete) => delete.targets.iter().for_each(|target| self.record_target(target)),
            Stmt::For(for_stmt) => self.record_target(&for_stmt.target),
            Stmt::With(with_stmt) => {
                for item in &with_stmt.items {
                    if let Some(vars) = item.optional_vars.as_deref() {
                        self.record_target(vars);
                    }
                }
            }
            _ => {}
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }
}

/// Where a store to a class variable lands.
#[derive(Debug, Clone, Copy)]
struct ClassVariableStore {
    /// The class that has it.
    class: Symbol,
    /// Its name.
    name: Symbol,
    /// The variable's live storage.
    item: ItemId,
    /// The variable's type.
    ty: TypeId,
    /// The type the storage keeps a value as, when the class may have none yet.
    present: Option<TypeId>,
}

impl ModuleBuilder<'_> {
    /// Scan `module` for the attribute stores that make a class variable live
    /// storage; see the file header.
    fn collect_class_attribute_stores(&mut self, module: &ModModule) {
        let mut stores = ClassAttributeStores::of(module);
        self.module_class_bases = std::mem::take(&mut stores.class_bases);
        // A module lowered by itself is the whole program.
        if self.program_classes.sketches.is_empty() && self.program_classes.module_names.is_empty() {
            let mut program = ProgramClasses::default();
            program.add(stores);
            program.add_copied_stores();
            program.kept_members = crate::kept_members::KeptMembers::of_modules(&[(self.path.clone(), module.clone())], &std::collections::BTreeSet::new());
            self.enter_program(std::rc::Rc::new(program));
        }
    }

    /// Lower the class variables of `class`'s body (every attribute it gives a
    /// value that is not enum or layout metadata, `descriptors` aside), before
    /// any method is lowered, onto the class item in `slot`.
    ///
    /// A variable the module stores to gets its storage global here, pushed
    /// onto `hir_module`. One without an annotation that instances may hold
    /// another value of (a subclass gives one, or the module stores it on an
    /// instance) gets an instance field, returned; an annotated one is a field
    /// already (`lowering/class_defaults.rs`).
    fn class_variables(
        &mut self,
        class: &StmtClassDef,
        slot: ItemId,
        descriptors: &HashSet<String>,
        hir_module: &mut Module,
    ) -> Result<Vec<Field>, SmeltError> {
        let class_name = self.class_text(slot);
        let source_name = class.name.as_str();
        let is_dataclass = self.class_is_dataclass(slot);
        let mut statics: Vec<smelt_hir::StaticField> = Vec::new();
        let mut instance_fields = Vec::new();
        for statement in &class.body {
            let (name, annotation, value, span) = match statement {
                Stmt::Assign(assign) => {
                    if is_class_metadata_assignment(assign) {
                        continue;
                    }
                    let [Expr::Name(target)] = assign.targets.as_slice() else {
                        return Err(SmeltError::unsupported(self.span(assign.range), format!("class '{class_name}': a class-level assignment must bind a single name")));
                    };
                    (target.id.as_str(), None, assign.value.as_ref(), self.span(assign.range))
                }
                Stmt::AnnAssign(StmtAnnAssign { target, annotation, value: Some(value), range, .. }) => {
                    let Expr::Name(name) = target.as_ref() else {
                        continue;
                    };
                    if is_dataclass && !writes_init(class) && !is_class_only(annotation) {
                        continue;
                    }
                    let Some(given) = (if is_dataclass { self.member_class_value(value) } else { Some(value.as_ref()) }) else {
                        continue;
                    };
                    (name.id.as_str(), Some(annotation.as_ref()), given, self.span(*range))
                }
                _ => continue,
            };
            if descriptors.contains(name) {
                continue;
            }
            let name_sym = self.intern_name(name);
            let inherited = self.class_symbol(slot).and_then(|class_sym| self.field_type_in_bases(class_sym, name_sym));
            let declared = match annotation.and_then(class_attribute_type) {
                Some(written) => Some(self.annotation_to_hir(written)?),
                None => inherited.or_else(|| self.class_variable(self.class_symbol(slot)?, name).map(|(above, _)| above.ty)),
            };
            let mut field = self.class_value(&class_name, name, declared, value, &statics, span)?;
            // One the program stores through a class is looked up when read, so
            // an instance holds only what is stored on it.
            let is_live = self.program_classes.is_live(&class_name, name);
            let is_stored_on_instances = self.program_classes.is_stored_on_an_instance(&class_name, name);
            let has_field = if is_live {
                is_stored_on_instances
            } else {
                annotation.is_some() || self.is_given_below(source_name, name) || is_stored_on_instances
            };
            if self.program_classes.is_stored_through(&class_name, name) {
                let storage = match (field.storage, field.value.clone()) {
                    (Some(storage), _) => storage,
                    (None, literal) => {
                        let symbol = self.intern_synthesized_name(&format!("{class_name}_{name}"));
                        let item = self.ctx.krate.push_item(Item::MutableGlobal(smelt_hir::MutableGlobalItem {
                            name: symbol,
                            ty: field.ty,
                            init: smelt_hir::MutableGlobalInit::Literal(literal.unwrap_or(Literal::None)),
                            visibility: Visibility::Public,
                            span,
                        }));
                        hir_module.items.push(item);
                        item
                    }
                };
                field.mutable = true;
                field.storage = Some(storage);
            }
            if has_field && (annotation.is_some() || (inherited.is_none() && !self.declares_field_of(&class_name, name_sym))) {
                // Known before any method is lowered: a constructor above the
                // attribute stores it too.
                let declared_field = Field {
                    name: name_sym,
                    ty: field.ty,
                    visibility: Visibility::Public,
                    optional: matches!(self.ctx.krate.types.get(field.ty), Some(Type::Optional(..))),
                    span,
                };
                let instance_field = self.kept_field(&class_name, &declared_field);
                self.class_fields.entry(class_name.clone()).or_default().push(instance_field.clone());
                if annotation.is_none() {
                    instance_fields.push(instance_field);
                }
            }
            statics.push(field);
            self.set_class_static_fields(slot, statics.clone());
        }
        statics.extend(self.stored_class_variables(&class_name, slot, self.span(class.range), hir_module));
        self.set_class_static_fields(slot, statics);
        Ok(instance_fields)
    }

    /// Whether the class being lowered as `class_name` has the field `name`.
    fn declares_field_of(&self, class_name: &str, name: Symbol) -> bool {
        self.class_fields.get(class_name).is_some_and(|fields| fields.iter().any(|field| field.name == name))
    }

    /// The name of the class item in `slot`.
    fn class_symbol(&self, slot: ItemId) -> Option<Symbol> {
        match self.item_ref(slot) {
            Item::Class(class) => Some(class.name),
            _ => None,
        }
    }

    /// The source name of the class item in `slot`, qualified.
    fn class_text(&self, slot: ItemId) -> String {
        self.class_symbol(slot).and_then(|name| self.ctx.krate.symbols.get(name)).unwrap_or_default().to_owned()
    }

    /// Whether the class item in `slot` is a dataclass.
    fn class_is_dataclass(&self, slot: ItemId) -> bool {
        matches!(self.item_ref(slot), Item::Class(class) if matches!(class.kind, ClassKind::DataclassLike { .. }))
    }

    /// The type of the instance field `name` a base of `class` declares.
    fn field_type_in_bases(&self, class: Symbol, name: Symbol) -> Option<TypeId> {
        let base = self.class_item_named(class)?.base;
        base.and_then(|parent| self.field_type_on_class(parent, name))
    }

    /// Store `fields` as the static fields of the class item in `slot`.
    fn set_class_static_fields(&mut self, slot: ItemId, fields: Vec<smelt_hir::StaticField>) {
        if let Some(Item::Class(class)) = usize::try_from(slot.0)
            .ok()
            .and_then(|index| self.ctx.krate.items.get_mut(index))
        {
            class.static_fields = fields;
        }
    }

    /// The class variable `member` of class `class_sym` or of the nearest
    /// class of its MRO declaring it, and whether `class_sym` itself declares it.
    ///
    /// An instance field or descriptor of that name declared on the way up
    /// does not stop the walk: callers that read through an instance check
    /// the instance attributes first.
    fn class_variable(&self, class_sym: Symbol, member: &str) -> Option<(smelt_hir::StaticField, bool)> {
        self.class_mro(class_sym).into_iter().find_map(|owner| {
            let class = self.class_item_named(owner)?;
            let field = class.static_fields.iter().find(|field| self.ctx.krate.symbols.get(field.name) == Some(member))?;
            Some((field.clone(), owner == class_sym))
        })
    }

    /// The class item named by `class_sym`, through this module's items.
    fn class_item_by_symbol(&self, class_sym: Symbol) -> Option<&Class> {
        let name = self.ctx.krate.symbols.get(class_sym)?;
        let item = self.items.get(name).copied()?;
        match self.item_ref(item) {
            Item::Class(class) => Some(class),
            _ => None,
        }
    }

    /// The class an attribute's receiver denotes as a class object: a class
    /// name (bare, module-qualified or that of a nested class, `Outer.Inner`),
    /// or the `cls` of a classmethod (bound to its own class, as `cls(...)`
    /// is). The flag is whether it is `cls`.
    fn class_object_receiver(&self, attr: &ruff_python_ast::ExprAttribute, body: &Body) -> Option<(Symbol, bool)> {
        if let Expr::Name(name) = attr.value.as_ref()
            && name.id.as_str() == "cls"
            && let Some(&local) = self.scope.locals.get("cls")
            && let Some(Type::Class { name: class_sym, .. }) = self.ctx.krate.types.get(Self::local_ty(body, local))
        {
            return Some((*class_sym, true));
        }
        let item = match attr.value.as_ref() {
            Expr::Attribute(class) => self.module_member_item(class)?,
            _ => self.items.get(self.class_member_path(attr)?.0).copied()?,
        };
        match self.item_ref(item) {
            Item::Class(class) => Some((class.name, false)),
            _ => None,
        }
    }

    /// The read of a class variable: its live storage, or its folded literal.
    fn class_variable_read(field: &smelt_hir::StaticField, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let kind = match (field.storage, &field.value) {
            (Some(item), _) => ExprKind::GlobalGet { item },
            (None, Some(value)) => ExprKind::Literal(value.clone()),
            (None, None) => return None,
        };
        Some(body.push_expr(HirExpr { kind, ty: field.ty, span }))
    }

    /// Lower `Class.NAME` / `cls.NAME` when it names a class variable of the
    /// class or one of its bases, or `None` so the caller falls through.
    fn class_static_member_expression(
        &mut self,
        attr: &ruff_python_ast::ExprAttribute,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some((class_sym, _)) = self.class_object_receiver(attr, body) else {
            return Ok(None);
        };
        let name = self.intern_name(attr.attr.as_str());
        Ok(self.class_attribute_read(class_sym, name, self.span(attr.range), body))
    }

    /// Lower `obj.NAME` read through an instance of a class with no instance
    /// attribute `NAME` but a class variable `NAME`: the class variable.
    ///
    /// `receiver` is `attr`'s receiver, lowered.
    fn instance_class_variable_read(
        &mut self,
        attr: &ruff_python_ast::ExprAttribute,
        receiver: smelt_hir::ExprId,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(&Type::Class { name: class_sym, .. }) = self.ctx.krate.types.get(Self::expr_ty(body, receiver)) else {
            return Ok(None);
        };
        let member = attr.attr.as_str();
        let member_sym = self.intern_name(member);
        if self.field_type_on_class(class_sym, member_sym).is_some() {
            return Ok(None);
        }
        if self.class_variable(class_sym, member).is_none() {
            return Ok(None);
        }
        let span = self.span(attr.range);
        if matches!(attr.value.as_ref(), Expr::Name(_)) || self.is_asked_of_instance(class_sym, member_sym) {
            return Ok(self.looked_up_in_class(receiver, member_sym, span, body));
        }
        // The receiver runs for its effects, then the class answers.
        let block = body.push_block(span);
        body.push_stmt_to_block(block, HirStmt::Expr(receiver));
        let Some(read) = self.looked_up_in_class(receiver, member_sym, span, body) else {
            return Ok(None);
        };
        Ok(Some(Self::block_result(Some(block), read, body)?))
    }

    /// Where a store to `attr` lands when it names a class variable: the
    /// variable's live storage for `Class.NAME` / `cls.NAME` on the class
    /// declaring it, or `None` when `attr` names no class variable.
    ///
    /// A store `CPython` would give a different meaning is refused: through a
    /// subclass (which creates the subclass's own attribute), through the
    /// `cls` of a class that has subclasses (which writes whichever class
    /// the method was called on), and through an instance with no instance
    /// attribute of that name (which creates the instance's own attribute).
    fn class_variable_store(
        &mut self,
        attr: &ruff_python_ast::ExprAttribute,
        body: &Body,
    ) -> Result<Option<ClassVariableStore>, SmeltError> {
        let member = attr.attr.as_str();
        let span = self.span(attr.range);
        let Some((class_sym, _)) = self.class_object_receiver(attr, body) else {
            return self.instance_class_variable_store(attr, body);
        };
        let Some((field, own)) = self.class_variable(class_sym, member) else {
            return Ok(None);
        };
        let class_name = self.ctx.krate.symbols.get(class_sym).unwrap_or_default();
        if !own {
            return Err(SmeltError::unsupported(
                span,
                format!(
                    "storing `{member}` through `{class_name}` gives it its own class attribute shadowing the inherited one; per-subclass class attributes are not modeled"
                ),
            ));
        }
        let Some(item) = field.storage else {
            return Err(SmeltError::unsupported(
                span,
                format!("class variable `{class_name}.{member}` has no storage for this store"),
            ));
        };
        let present = self.absent_storage(&field).and_then(|storage| match self.ctx.krate.types.get(storage) {
            Some(&Type::Optional(kept, _)) => Some(kept),
            _ => None,
        });
        Ok(Some(ClassVariableStore { class: class_sym, name: field.name, item, ty: field.ty, present }))
    }

    /// Refuse a store through an instance to a class variable the instance
    /// has no attribute for (see [`Self::class_variable_store`]).
    fn instance_class_variable_store(
        &mut self,
        attr: &ruff_python_ast::ExprAttribute,
        body: &Body,
    ) -> Result<Option<ClassVariableStore>, SmeltError> {
        let Expr::Name(receiver) = attr.value.as_ref() else {
            return Ok(None);
        };
        let Some(&local) = self.scope.locals.get(receiver.id.as_str()) else {
            return Ok(None);
        };
        let Some(&Type::Class { name: class_sym, .. }) = self.ctx.krate.types.get(Self::local_ty(body, local)) else {
            return Ok(None);
        };
        let member = attr.attr.as_str();
        let member_sym = self.intern_name(member);
        if self.field_type_on_class(class_sym, member_sym).is_some()
            || self.class_variable(class_sym, member).is_none()
        {
            return Ok(None);
        }
        Err(SmeltError::unsupported(
            self.span(attr.range),
            format!(
                "storing `{}.{member}` gives the instance its own attribute shadowing the class variable; assign `self.{member}` at the top of `__init__` to declare it",
                receiver.id
            ),
        ))
    }

    /// Lower `target = value` when `target` is a class variable, or `None`.
    fn class_variable_assign(
        &mut self,
        target: &Expr,
        value: &Expr,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Option<Result<(), SmeltError>> {
        let Expr::Attribute(attr) = target else {
            return None;
        };
        let store = match self.class_variable_store(attr, body) {
            Ok(store) => store?,
            Err(error) => return Some(Err(error)),
        };
        let span = self.span(attr.range);
        let result = (|| {
            let written = self.expression_with_hint(value, body, Some(store.ty))?;
            let stored = self.at_dynamic_slot(written, store.ty, body)?;
            let stored_ty = Self::expr_ty(body, stored);
            let is_absent = matches!(self.ctx.krate.types.get(stored_ty), Some(Type::None(_))) && self.admits_none_member(store.ty);
            if !is_absent && !self.type_assignable_to(stored_ty, store.ty) {
                return Err(SmeltError::unsupported(
                    span,
                    format!("this assignment changes the type of class variable `{}`", attr.attr),
                ));
            }
            self.store_class_variable(store, (stored, span), body, block);
            Ok(())
        })();
        Some(result)
    }

    /// Lower `target op= value` when `target` is a class variable, or `None`.
    fn class_variable_aug_assign(
        &mut self,
        aug: &StmtAugAssign,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Option<Result<(), SmeltError>> {
        let Expr::Attribute(attr) = aug.target.as_ref() else {
            return None;
        };
        let store = match self.class_variable_store(attr, body) {
            Ok(store) => store?,
            Err(error) => return Some(Err(error)),
        };
        let span = self.span(aug.range);
        let result = (|| {
            let Some(current) = self.class_attribute_read(store.class, store.name, span, body) else {
                return Ok(());
            };
            // A value updated in place is still stored: from now on the class
            // has its own.
            let updated = match self.augmented_value((current, "class variable"), aug, body, block)? {
                None if store.present.is_none() => return Ok(()),
                None => current,
                Some(value) => value,
            };
            self.store_class_variable(store, (updated, span), body, block);
            Ok(())
        })();
        Some(result)
    }

    /// Store `value` where `store` says.
    fn store_class_variable(&self, store: ClassVariableStore, (value, span): (smelt_hir::ExprId, Span), body: &mut Body, block: smelt_hir::BlockId) {
        let kept = store.present.map_or(value, |present| self.beside_absence_value(value, present, body));
        let ty = store.present.unwrap_or(store.ty);
        let set = body.push_expr(HirExpr { kind: ExprKind::GlobalSet { item: store.item, value: kept }, ty, span });
        body.push_stmt_to_block(block, HirStmt::Expr(set));
    }
}

/// Whether the annotation of a class attribute says it is the class's alone
/// (`ClassVar[int]`), so a dataclass makes no field of it.
fn is_class_only(annotation: &Expr) -> bool {
    match annotation {
        Expr::Name(name) => name.id.as_str() == "ClassVar",
        Expr::Attribute(attribute) => attribute.attr.as_str() == "ClassVar",
        Expr::Subscript(subscript) => is_class_only(&subscript.value),
        Expr::StringLiteral(text) => ruff_python_parser::parse_expression(text.value.to_str()).is_ok_and(|parsed| is_class_only(parsed.expr())),
        _ => false,
    }
}

/// The type the annotation of a class attribute declares: `int` in
/// `ClassVar[int]` and `Final[int]`; `None` when it names none and the type is
/// the value's.
fn class_attribute_type(annotation: &Expr) -> Option<&Expr> {
    let is_qualifier = |expr: &Expr| match expr {
        Expr::Name(name) => matches!(name.id.as_str(), "ClassVar" | "Final"),
        Expr::Attribute(attribute) => matches!(attribute.attr.as_str(), "ClassVar" | "Final"),
        _ => false,
    };
    match annotation {
        Expr::Subscript(subscript) if is_qualifier(&subscript.value) => class_attribute_type(&subscript.slice),
        _ if is_qualifier(annotation) => None,
        _ => Some(annotation),
    }
}
