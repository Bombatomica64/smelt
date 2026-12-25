// The names of the module that wrote a method, for a class of another module
// that has a copy of it.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// A function looks its names up in the module it is written in. A class method
// that a class of another module inherits is lowered once more for that class
// (`class_call_dispatch.rs`), and `label()` in it is still the `label` of the
// first module, whatever the second one calls `label`. So each module leaves
// what its names mean when it is done, and such a copy is lowered with those,
// at its own place in its own file.

/// What the names of one module mean, once the module is lowered.
#[derive(Debug, Default)]
struct WrittenNames {
    /// The classes it defines, by their last names.
    classes: Vec<String>,
    /// Its file.
    file_id: Option<FileId>,
    /// Its path.
    path: String,
    /// Whether it is the program's entry.
    is_entry: bool,
    /// Its functions, classes and globals, and those it imports.
    items: HashMap<String, ItemId>,
    /// Its module variables.
    module_variables: HashMap<String, ModuleVariable>,
    /// The names it binds once.
    module_single_binding: HashSet<String>,
    /// Its type aliases.
    type_aliases: HashMap<String, TypeAliasDef>,
    /// Its type variables.
    type_param_names: Vec<String>,
    /// The modules it imports.
    module_namespaces: HashMap<String, HashMap<String, ItemId>>,
    /// What it imports each name from.
    import_aliases: HashMap<String, String>,
    /// How its functions pack their arguments.
    function_variadics: HashMap<String, FunctionVariadics>,
    /// Its shared default values.
    shared_defaults: Vec<(TextRange, ItemId)>,
    /// The types `ty` found in it.
    resolved_types: crate::ty_resolve::ResolvedTypes,
    /// Its bindings, by place.
    bindings: ModuleBindings,
    /// The stores of its memoized functions.
    memo_stores: HashMap<String, MemoStore>,
    /// Its exception classes.
    exceptions: ExceptionNames,
    /// Its named tuples.
    named_tuple_fields: HashMap<String, Vec<String>>,
}

/// The exception classes of one module, each by its name.
#[derive(Debug, Default)]
struct ExceptionNames {
    /// See [`ModuleBuilder::exception_classes`].
    classes: HashMap<String, Vec<String>>,
    /// See [`ModuleBuilder::exception_constructors`].
    constructors: HashMap<String, ExceptionConstructor>,
    /// See [`ModuleBuilder::exception_args_getters`].
    args_getters: HashMap<String, ItemId>,
}

/// A copy of a class method that a class of another module writes.
struct ForeignCopy {
    /// The class that writes it, by its last name.
    giver: String,
    /// The method.
    function: StmtFunctionDef,
    /// Its place among the items.
    slot: ItemId,
}

impl ModuleBuilder<'_> {
    /// Exchange what names mean here with `names`.
    fn exchange_names(&mut self, names: &mut WrittenNames) {
        let own = self.file_id;
        self.file_id = names.file_id.unwrap_or(own);
        names.file_id = Some(own);
        std::mem::swap(&mut self.path, &mut names.path);
        std::mem::swap(&mut self.is_entry, &mut names.is_entry);
        std::mem::swap(&mut self.items, &mut names.items);
        std::mem::swap(&mut self.module_variables, &mut names.module_variables);
        std::mem::swap(&mut self.module_single_binding, &mut names.module_single_binding);
        std::mem::swap(&mut self.type_aliases, &mut names.type_aliases);
        std::mem::swap(&mut self.type_param_names, &mut names.type_param_names);
        std::mem::swap(&mut self.module_namespaces, &mut names.module_namespaces);
        std::mem::swap(&mut self.import_aliases, &mut names.import_aliases);
        std::mem::swap(&mut self.function_variadics, &mut names.function_variadics);
        std::mem::swap(&mut self.shared_defaults, &mut names.shared_defaults);
        std::mem::swap(&mut self.resolved_types, &mut names.resolved_types);
        std::mem::swap(&mut self.bindings, &mut names.bindings);
        std::mem::swap(&mut self.memo_stores, &mut names.memo_stores);
        std::mem::swap(&mut self.exception_classes, &mut names.exceptions.classes);
        std::mem::swap(&mut self.exception_constructors, &mut names.exceptions.constructors);
        std::mem::swap(&mut self.exception_args_getters, &mut names.exceptions.args_getters);
        std::mem::swap(&mut self.named_tuple_fields, &mut names.named_tuple_fields);
    }

    /// Leave what the names of this module, now lowered, mean to the modules
    /// lowered after it.
    fn leave_names(&mut self) {
        let classes = self.module_class_bases.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
        if classes.is_empty() {
            return;
        }
        let mut names = WrittenNames { classes, ..WrittenNames::default() };
        self.exchange_names(&mut names);
        self.program_classes.written_names.borrow_mut().push(names);
    }

    /// Run `lower` for the class `class_name` of this module with what names
    /// mean in the module of the class `giver`.
    fn with_names_of<T>(&mut self, giver: &str, class_name: &str, lower: impl FnOnce(&mut Self) -> T) -> T {
        let program = std::rc::Rc::clone(&self.program_classes);
        let found = {
            let mut written = program.written_names.borrow_mut();
            written.iter_mut().find(|names| names.classes.iter().any(|class| class == giver)).map(std::mem::take)
        };
        let Some(mut names) = found else {
            return lower(self);
        };
        // The classes of this module are found by name through what holds one,
        // the class with the copy first of all.
        let own_classes = self
            .items
            .iter()
            .filter(|(name, item)| *name == class_name || (matches!(self.item_ref(**item), Item::Class(_)) && !names.items.contains_key(*name)))
            .map(|(name, item)| (name.clone(), *item))
            .collect::<Vec<_>>();
        names.items.extend(own_classes);
        let own_type = self.type_aliases.get("Self").cloned();
        self.exchange_names(&mut names);
        let written_type = own_type.and_then(|class| self.type_aliases.insert("Self".to_owned(), class));
        let result = lower(self);
        self.type_aliases.remove("Self");
        self.type_aliases.extend(written_type.map(|class| ("Self".to_owned(), class)));
        self.exchange_names(&mut names);
        let mut written = program.written_names.borrow_mut();
        if let Some(place) = written.iter_mut().find(|place| place.classes.is_empty()) {
            *place = names;
        }
        result
    }

    /// Whether this module defines the class `class`.
    fn defines_class(&self, class: &str) -> bool {
        self.module_class_bases.iter().any(|(name, _)| name == bare_class_name(class))
    }

    /// Give the copies that the class `class_name` has of class methods another
    /// module writes their places, so that every body finds them.
    fn reserve_foreign_copies(&mut self, class_name: &str, class: Symbol) -> Vec<ForeignCopy> {
        let program = std::rc::Rc::clone(&self.program_classes);
        let mut copies = Vec::new();
        for (writer, function) in program.copied_methods(class_name) {
            if self.defines_class(writer) {
                continue;
            }
            let giver = bare_class_name(writer).to_owned();
            let method = self.intern_name(function.name.as_str());
            let (return_ty, span) = self.with_names_of(&giver, class_name, |this| {
                let returned = this.resolve_return_ty(function, function.returns.as_deref(), ReturnOwner::Method);
                (returned.unwrap_or_else(|| this.intern_type(Type::UNDEFINED)), this.span(function.range))
            });
            let slot = self.ctx.krate.push_item(Item::Function(Function {
                name: method,
                span,
                type_params: Vec::new(),
                params: Vec::new(),
                rest: None,
                required_params: None,
                length: None,
                return_ty,
                is_async: false,
                is_test: false,
                body: None,
                owner: FunctionOwner::ClassStaticMethod { class, method },
            }));
            self.class_static_methods.entry(class_name.to_owned()).or_default().insert(function.name.to_string(), slot);
            copies.push(ForeignCopy { giver, function: function.clone(), slot });
        }
        copies
    }

    /// Lower each of `copies`, reserved above, for the class `target`.
    fn lower_foreign_copies(&mut self, copies: Vec<ForeignCopy>, target: &MaterializedClassTarget<'_>) -> Result<Vec<ItemId>, SmeltError> {
        copies
            .into_iter()
            .map(|copy| {
                let queued = self.deferred_bodies.len();
                let lowered = self.with_names_of(&copy.giver, target.name, |this| {
                    this.class_method_with_receiver(target.name, target.symbol, target.ty, &copy.function, false, Some(copy.slot))
                });
                for body in self.deferred_bodies.iter_mut().skip(queued) {
                    body.written_beside = Some((copy.giver.clone(), target.name.to_owned()));
                }
                lowered
            })
            .collect()
    }
}
