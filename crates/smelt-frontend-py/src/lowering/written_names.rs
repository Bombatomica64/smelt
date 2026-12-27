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

/// One module of the program, in the order they are lowered.
#[derive(Debug, Default)]
struct WrittenModule {
    /// The name it is imported by.
    module: String,
    /// The classes it defines, by their last names.
    classes: Vec<String>,
    /// The methods they define.
    methods: HashSet<String>,
    /// Its classes with type parameters.
    generic_classes: HashSet<String>,
    /// Whether it is lowered.
    is_left: bool,
    /// What its names mean. Those of the module whose names are in use are in
    /// the builder.
    names: WrittenNames,
}

/// What the names of one module mean, once the module is lowered.
#[derive(Debug, Default)]
struct WrittenNames {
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
    /// What it exports.
    exports: HashMap<String, ItemId>,
    /// Its functions.
    generic_functions: HashMap<String, std::rc::Rc<StmtFunctionDef>>,
    /// Their overloads.
    overloads: HashMap<String, Vec<StmtFunctionDef>>,
    /// The call lowered as if its function had none.
    undescribed_call: Option<TextRange>,
    /// Its protocols of functions.
    callable_protocols: HashMap<String, LocalCallback>,
    /// Its classes.
    module_classes: HashMap<String, std::rc::Rc<StmtClassDef>>,
    /// Its classes generic over a `ParamSpec`.
    spec_classes: std::collections::BTreeMap<String, String>,
    /// Its `ParamSpec`s.
    param_specs: std::collections::BTreeSet<String>,
    /// Its `TypeVarTuple`s.
    tuple_params: std::collections::BTreeSet<String>,
    /// Its classes generic over one.
    tuple_classes: std::collections::BTreeMap<String, TupleClass>,
    /// Its type aliases generic over one.
    tuple_aliases: std::collections::BTreeMap<String, TupleAlias>,
    /// The copies of its functions.
    function_instances: HashMap<(String, CallSolution), String>,
    /// Its functions that run only as copies.
    lowered_per_call: std::collections::BTreeMap<String, SmeltError>,
    /// The calls of its functions that ask for no copy.
    uncopied_calls: std::collections::BTreeSet<(String, String)>,
    /// The body being lowered.
    lowering_body: Option<String>,
    /// The types of arguments, by place.
    argument_types: HashMap<(TextRange, Vec<TypeId>), TypeId>,
    /// What its type variables say.
    type_var_facts: HashMap<String, TypeParamFacts>,
    /// What the type parameters of its classes say.
    class_param_facts: HashMap<Symbol, Vec<TypeParamFacts>>,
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
        self.exchange_definitions(names);
    }

    /// Exchange what this module defines with `names`.
    fn exchange_definitions(&mut self, names: &mut WrittenNames) {
        std::mem::swap(&mut self.exports, &mut names.exports);
        std::mem::swap(&mut self.generic_functions, &mut names.generic_functions);
        std::mem::swap(&mut self.overloads, &mut names.overloads);
        std::mem::swap(&mut self.undescribed_call, &mut names.undescribed_call);
        std::mem::swap(&mut self.callable_protocols, &mut names.callable_protocols);
        std::mem::swap(&mut self.module_classes, &mut names.module_classes);
        std::mem::swap(&mut self.spec_classes, &mut names.spec_classes);
        std::mem::swap(&mut self.param_specs, &mut names.param_specs);
        std::mem::swap(&mut self.tuple_params, &mut names.tuple_params);
        std::mem::swap(&mut self.tuple_classes, &mut names.tuple_classes);
        std::mem::swap(&mut self.tuple_aliases, &mut names.tuple_aliases);
        std::mem::swap(&mut self.function_instances, &mut names.function_instances);
        std::mem::swap(&mut self.lowered_per_call, &mut names.lowered_per_call);
        std::mem::swap(&mut self.uncopied_calls, &mut names.uncopied_calls);
        std::mem::swap(&mut self.lowering_body, &mut names.lowering_body);
        std::mem::swap(&mut self.argument_types, &mut names.argument_types);
        std::mem::swap(&mut self.type_var_facts, &mut names.type_var_facts);
        std::mem::swap(&mut self.class_param_facts, &mut names.class_param_facts);
    }

    /// Take the place of the module now to be lowered among those of
    /// `program`.
    fn enter_program(&mut self, program: std::rc::Rc<ProgramClasses>) {
        self.program_classes = program;
        let module = self.program_module_name().unwrap_or_else(|| module_name_from_path(&self.path));
        let mut modules = self.program_classes.modules.borrow_mut();
        self.module_slot = modules.len();
        modules.push(WrittenModule { module, ..WrittenModule::default() });
    }

    /// Leave what the names of this module, now lowered, mean to the modules
    /// lowered after it.
    fn leave_names(&mut self) {
        let classes = self.module_class_bases.iter().map(|(name, _)| name.clone()).collect();
        let functions = self.module_classes.values().flat_map(|class| &class.body);
        let methods = functions.filter_map(|stmt| if let Stmt::FunctionDef(function) = stmt { Some(function.name.to_string()) } else { None }).collect();
        let generic_classes = self.module_classes.values().filter(|class| !self.class_type_param_names(class).is_empty()).map(|class| class.name.to_string()).collect();
        let mut names = WrittenNames::default();
        self.exchange_names(&mut names);
        if let Some(module) = self.program_classes.modules.borrow_mut().get_mut(self.module_slot) {
            *module = WrittenModule { module: std::mem::take(&mut module.module), classes, methods, generic_classes, is_left: true, names };
        }
    }

    /// Put `names` at `slot` and take what is there.
    fn exchange_slot(&self, slot: usize, names: WrittenNames) -> WrittenNames {
        self.program_classes.modules.borrow_mut().get_mut(slot).map_or_default(|module| std::mem::replace(&mut module.names, names))
    }

    /// Run `lower` with what names mean in the module at `slot`.
    fn in_module<T>(&mut self, slot: usize, lower: impl FnOnce(&mut Self) -> T) -> T {
        let here = self.module_slot;
        if slot == here {
            return lower(self);
        }
        let mut names = self.exchange_slot(slot, WrittenNames::default());
        self.exchange_names(&mut names);
        self.exchange_slot(here, names);
        self.module_slot = slot;
        let result = lower(self);
        let mut own = self.exchange_slot(here, WrittenNames::default());
        self.exchange_names(&mut own);
        self.exchange_slot(slot, own);
        self.module_slot = here;
        result
    }

    /// Run `lower` for the class `class_name` of this module with what names
    /// mean in the module of the class `giver`.
    fn with_names_of<T>(&mut self, giver: &str, class_name: &str, lower: impl FnOnce(&mut Self) -> T) -> T {
        let Some(slot) = self.program_classes.slot_of_class(giver) else {
            return lower(self);
        };
        // The classes of this module are found by name through what holds one,
        // the class with the copy first of all.
        let own_classes = self.items.iter().filter(|(_, item)| matches!(self.item_ref(**item), Item::Class(_))).map(|(name, item)| (name.clone(), *item)).collect::<Vec<_>>();
        let own_type = self.type_aliases.get("Self").cloned();
        self.in_module(slot, |this| {
            for (name, item) in own_classes {
                if name == class_name || !this.items.contains_key(&name) {
                    this.items.insert(name, item);
                }
            }
            let written_type = own_type.and_then(|class| this.type_aliases.insert("Self".to_owned(), class));
            let result = lower(this);
            this.type_aliases.remove("Self");
            this.type_aliases.extend(written_type.map(|class| ("Self".to_owned(), class)));
            result
        })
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
                let own = this.own_class_type(class);
                let copy = this.at_arguments_of(own, &giver, function);
                let returned = this.resolve_return_ty(&copy, copy.returns.as_deref(), ReturnOwner::Method);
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
                    let function = this.at_arguments_of(target.ty, &copy.giver, &copy.function);
                    this.class_method_with_receiver(target.name, target.symbol, target.ty, &function, false, Some(copy.slot))
                });
                for body in self.deferred_bodies.iter_mut().skip(queued) {
                    body.written_beside = Some((copy.giver.clone(), target.name.to_owned()));
                }
                lowered
            })
            .collect()
    }
}
