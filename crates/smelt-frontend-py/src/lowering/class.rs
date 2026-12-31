/// Accumulated results of walking a class body: fields, constructor/method
/// item ids, and enum/abstract-method metadata used to assemble the class item.
struct ClassBodyLowering {
    /// Instance fields declared via annotated assignments.
    fields: Vec<Field>,
    /// Item id of the user-defined `__init__`, if any.
    constructor_id: Option<ItemId>,
    /// Item ids of non-constructor methods in declaration order.
    method_ids: Vec<ItemId>,
    /// Item ids of `@staticmethod` methods in declaration order.
    static_methods: Vec<ItemId>,
    /// Static (class-level) fields declared by bare/annotated class-body
    /// assignments with a concrete literal initializer.
    static_fields_out: Vec<smelt_hir::StaticField>,
    /// Abstract-method signatures collected from `@abstractmethod` members.
    abstract_methods: Vec<MethodSig>,
    /// Read-only descriptors declared by source `@property` getters.
    property_descriptors: Vec<smelt_hir::Descriptor>,
    /// The type arguments given to the first program base.
    base_args: Vec<TypeId>,
    /// The program bases after the first (multiple inheritance).
    extra_bases: Vec<Symbol>,
}

/// The `enum` base class a class statement derives from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnumBase {
    /// `enum.Enum`: members are singleton instances (`lowering/enums.rs`).
    Enum,
    /// `enum.IntEnum`: the members are also `int`s (`lowering/int_enums.rs`).
    IntEnum,
    /// `enum.StrEnum`: the members are also `str`s.
    StrEnum,
    /// `(int, enum.Enum)` or `(str, enum.Enum)`: the members are also `int`s or
    /// `str`s, and are shown as an `Enum`'s.
    Mixed(smelt_hir::PyEnumData),
}

impl EnumBase {
    /// What the members also are.
    const fn also(self) -> Option<smelt_hir::PyEnumData> {
        match self {
            Self::Enum => None,
            Self::IntEnum => Some(smelt_hir::PyEnumData::Int),
            Self::StrEnum => Some(smelt_hir::PyEnumData::Str),
            Self::Mixed(data) => Some(data),
        }
    }

    /// Whether `str` of a member is that of its value.
    const fn shows_value(self) -> bool {
        matches!(self, Self::IntEnum | Self::StrEnum)
    }
}

/// What a class statement's bases and `metaclass=` keyword contribute.
struct ClassBases {
    /// Whether an `abc.ABC` base or `abc.ABCMeta` metaclass marks the class abstract.
    is_abstract: bool,
    /// The `enum` base the class derives from, if any.
    enum_base: Option<EnumBase>,
    /// The first non-marker base class, if any.
    base: Option<Symbol>,
    /// The type arguments the class gives that base (`Box[int]`).
    base_args: Vec<TypeId>,
    /// The non-marker base classes after the first (multiple inheritance).
    extra_bases: Vec<Symbol>,
    /// Whether a `typing.Protocol` base makes the class a structural
    /// interface; see [`ModuleBuilder::protocol_def`].
    is_protocol: bool,
    /// For a protocol, the protocols it extends (its other bases).
    protocol_parents: Vec<smelt_hir::InterfaceHeritage>,
}

/// The program classes a class extends.
struct ProgramBases {
    /// The first one, whose fields the class carries.
    base: Option<Symbol>,
    /// The type arguments given to it.
    base_args: Vec<TypeId>,
    /// The others (multiple inheritance).
    extra_bases: Vec<Symbol>,
}

/// The methods and the plain attributes a protocol requires, each with the
/// protocol that writes it.
type ProtocolMembers = (Vec<(Symbol, MethodSig)>, Vec<(Symbol, Field)>);

/// A method as a protocol compares it: its receiver left out.
struct MemberSignature {
    /// Its name.
    name: Symbol,
    /// The types it takes.
    params: Vec<TypeId>,
    /// The type it gives.
    return_ty: TypeId,
}

/// What a `typing.Protocol` class's bases declare.
struct ProtocolBases {
    /// Type parameters of a generic protocol (`Protocol[T]`).
    type_params: Vec<TypeParamDef>,
    /// The protocols it extends.
    parents: Vec<smelt_hir::InterfaceHeritage>,
}

impl ModuleBuilder<'_> {
    /// Lower a module-level Python class definition into the current HIR module.
    fn class_def(
        &mut self,
        class: &StmtClassDef,
        module: &ModModule,
        hir_module: &mut Module,
    ) -> Result<(), SmeltError> {
        self.class_def_named(class, class.name.as_str(), module, hir_module)
    }

    /// Lower a class definition under its qualified name (`__qualname__`).
    ///
    /// The class's entry in `class_fields` is rolled back when lowering it
    /// fails, so a class that errors half-way through its body does not leave
    /// the fields it had collected so far for later field lookups to find.
    /// (Fields another class's materialized descriptors merged into a
    /// *different* class are that class's business and are kept.)
    fn class_def_named(
        &mut self,
        class: &StmtClassDef,
        class_name_str: &str,
        module: &ModModule,
        hir_module: &mut Module,
    ) -> Result<(), SmeltError> {
        let expanded = self.with_dict_methods(class)?;
        let base_definition = expanded.as_ref().unwrap_or(class);
        let specialized = self.with_callback_instances(base_definition)?;
        let definition = specialized.as_ref().unwrap_or(base_definition);
        let before = self.class_fields.get(class_name_str).cloned();
        // The class's own parameters are type parameters in its fields and
        // methods.
        let params = self.class_type_param_names(class);
        let enclosing = std::mem::replace(&mut self.function_type_params, params.clone());
        let enclosing_bounds = self.enter_bounds(&params, class.type_params.as_deref(), ParamBounds::new());
        let result = self.lower_class_def(definition, class_name_str, module, hir_module);
        self.param_bounds = enclosing_bounds;
        self.function_type_params = enclosing;
        if result.is_err() {
            // The queued methods depend on the layout we are rolling back.
            // Lowering them afterwards would report their own fields as missing.
            self.deferred_bodies.retain(|job| {
                !class.range.contains_range(job.func.range)
                    || job.scope.qualname.as_deref().and_then(|name| name.rsplit_once('.'))
                        .is_none_or(|(owner, _)| owner != class_name_str)
            });
            match before {
                Some(fields) => {
                    self.class_fields.insert(class_name_str.to_owned(), fields);
                }
                None => {
                    self.class_fields.remove(class_name_str);
                }
            }
        }
        result
    }

    /// The body of [`Self::class_def_named`].
    ///
    /// A class nested in a class body (`class Outer: class Inner: ...`) is a
    /// class object stored as an attribute of the enclosing class; it closes
    /// over nothing from that body, because Python resolves the names a class
    /// body leaves unbound in module scope. It is therefore hoisted to a
    /// module-level type named by its qualified name, `Outer.Inner`, the way a
    /// Rust port would declare a separate struct for it. Nested classes are
    /// lowered before the class that contains them, so the enclosing class's
    /// methods can construct and annotate `Outer.Inner`; see
    /// [`Self::nested_class_path`] for how those references resolve.
    fn lower_class_def(
        &mut self,
        class: &StmtClassDef,
        class_name_str: &str,
        module: &ModModule,
        hir_module: &mut Module,
    ) -> Result<(), SmeltError> {
        for body_stmt in &class.body {
            if let Stmt::ClassDef(inner) = body_stmt {
                let qualified = format!("{class_name_str}.{}", inner.name);
                self.class_def_named(inner, &qualified, module, hir_module)?;
            }
        }
        let span = self.span(class.range);
        let class_sym = self.intern_name(class_name_str);
        self.record_written_name(class_name_str);
        let class_ty = self.own_class_type(class_sym);
        let materialized = self.materialized_class_definition(class_name_str).cloned();

        // --- Decorator check: only `dataclasses.dataclass` is allowed ---
        let mut kind =
            self.class_kind_from_decorators(class, materialized.as_ref(), span, class_name_str)?;

        // --- Metaclass and base classes ---
        let ClassBases {
            is_abstract: is_abstract_class,
            enum_base,
            base: declared_base,
            base_args,
            extra_bases,
            is_protocol,
            protocol_parents,
        } = self.resolve_class_bases(class, materialized.as_ref(), span, class_name_str)?;
        let param_names = self.function_type_params.clone();
        let type_params = self.type_param_defs(&param_names, span);
        // An exception root's base is a builtin exception class, which is no
        // program class: what it contributes is synthesized on the root
        // (`exception_root_members`).
        let base = if self.inherits_dict(class) {
            Some(self.intern_name(DICT_BASE))
        } else {
            declared_base.filter(|_| !self.is_exception_root(class_name_str))
        };
        if is_protocol {
            return self.protocol_def(
                class,
                class_name_str,
                ProtocolBases {
                    type_params,
                    parents: protocol_parents,
                },
                hir_module,
            );
        }
        if is_abstract_class {
            kind = ClassKind::Abstract;
        }
        // A `typing.NamedTuple` class is an immutable record whose `__init__`,
        // `__repr__` and `__eq__` are a frozen dataclass's (`Point(x=1,
        // y=2)`), plus the tuple behaviour `named_tuple.rs` lowers.
        if self.named_tuple_fields.contains_key(class_name_str) {
            kind = ClassKind::DataclassLike { frozen: true, compared: None };
        }

        // --- Fields and methods ---
        let target = MaterializedClassTarget {
            name: class_name_str,
            symbol: class_sym,
            ty: class_ty,
            span,
        };
        let enclosing = self.type_aliases.get("Self").cloned();
        let body = self.lower_class_body(
            class,
            materialized.as_ref(),
            &target,
            ProgramBases { base, base_args, extra_bases },
            &type_params,
            enum_base,
            &mut kind,
            hir_module,
        );
        let finished = body.and_then(|(mut lowered, class_item_id)| {
            self.finalize_class_definition(
                class,
                materialized.as_ref(),
                &target,
                module,
                base,
                type_params,
                kind,
                &mut lowered,
                class_item_id,
                hir_module,
            )
        });
        self.set_own_type(enclosing);
        finished
    }

    /// Make `Self` stand for `own_type`, or for nothing outside a class.
    fn set_own_type(&mut self, own_type: Option<TypeAliasDef>) {
        self.type_aliases.remove("Self");
        self.type_aliases.extend(own_type.map(|class| ("Self".to_owned(), class)));
    }

    /// Determine the class kind from its decorators, validating that only
    /// `dataclasses.dataclass` (or a materialized dataclass) is present.
    ///
    /// A decorator counts as the dataclass decorator when it denotes
    /// `dataclasses.dataclass` through the module's bindings, called
    /// (`@dataclass(frozen=True)`) or not, whatever its spelling.
    fn class_kind_from_decorators(
        &self,
        class: &StmtClassDef,
        materialized: Option<&smelt_specialize::ClassDefinition>,
        span: Span,
        class_name_str: &str,
    ) -> Result<ClassKind, SmeltError> {
        let mut kind = if materialized.is_some_and(|manifest_class| {
            manifest_class
                .metadata
                .iter()
                .any(|metadata| metadata.key == "python.dataclass_fields")
        }) {
            ClassKind::DataclassLike { frozen: false, compared: None }
        } else {
            ClassKind::Plain
        };
        let runtime_decorators = if materialized.is_none() {
            class.decorator_list.as_slice()
        } else {
            &[]
        };
        let scope = self.bindings.class_statement_scope(class.range.start());
        let owner = format!("class '{class_name_str}'");
        for dec in runtime_decorators {
            let callee = ruff_python_ast::helpers::map_callable(&dec.expression);
            if self.denoted_stdlib_name(callee, scope, &owner)? == Some(StdlibName::Dataclass) {
                kind = ClassKind::DataclassLike {
                    frozen: decorator_frozen_kwarg(dec),
                    compared: None,
                };
                continue;
            }
            match dotted_name(callee) {
                Some(other) => {
                    return Err(SmeltError::unsupported_decorator(
                        span,
                        class_name_str,
                        &other,
                    ));
                }
                None => {
                    return Err(SmeltError::unsupported(
                        span,
                        format!(
                            "class '{class_name_str}': complex decorator expressions are not supported"
                        ),
                    ));
                }
            }
        }
        Ok(kind)
    }

    /// Resolve the metaclass abstractness flag, generic type parameters, and the
    /// single supported base class of a class definition.
    ///
    /// Each base and the `metaclass=` keyword are matched by what they denote
    /// through the module's bindings (see [`Self::denoted_stdlib_name`]):
    /// `builtins.object`, `abc.ABC` and `typing.Generic[...]` are markers that
    /// add no base; `abc.ABCMeta` is the only supported metaclass; an
    /// `enum.IntEnum` base makes the class an integer enumeration and is
    /// recorded under its own name, `IntEnum`. A `typing.Protocol` base is
    /// lowered as a structural interface (see [`Self::protocol_def`]).
    fn resolve_class_bases(
        &mut self,
        class: &StmtClassDef,
        materialized: Option<&smelt_specialize::ClassDefinition>,
        span: Span,
        class_name_str: &str,
    ) -> Result<ClassBases, SmeltError> {
        let scope = self.bindings.class_statement_scope(class.range.start());
        let owner = format!("class '{class_name_str}'");
        let mut bases = ClassBases {
            is_abstract: false,
            enum_base: None,
            base: None,
            base_args: Vec::new(),
            extra_bases: Vec::new(),
            is_protocol: false,
            protocol_parents: Vec::new(),
        };
        let Some(args) = class.arguments.as_deref() else {
            return Ok(bases);
        };

        // --- Metaclass check ---
        for kw in args.keywords.iter() {
            if kw.arg.as_ref().map(|a| a.as_str()) == Some("metaclass") {
                if self.denoted_stdlib_name(&kw.value, scope, &owner)? == Some(StdlibName::AbcMeta)
                {
                    bases.is_abstract = true;
                } else if materialized.is_none() {
                    return Err(SmeltError::no_metaclass(span, class_name_str));
                }
            }
        }

        // --- Base classes ---
        let mut positional: Vec<(&Expr, Option<StdlibName>)> = Vec::new();
        for base_expr in args.args.iter() {
            let denoted = self.denoted_stdlib_name(
                ruff_python_ast::helpers::map_subscript(base_expr),
                scope,
                &owner,
            )?;
            match denoted {
                // A named tuple's behaviour is synthesized on the class
                // itself (`named_tuple.rs`); the marker adds no base.
                // `Generic[..]` lists the parameters
                // (`class_type_param_names`).
                Some(StdlibName::Object | StdlibName::NamedTuple | StdlibName::Generic) => {}
                Some(StdlibName::Protocol) => {
                    bases.is_protocol = true;
                }
                Some(StdlibName::Abc) => bases.is_abstract = true,
                _ => positional.push((base_expr, denoted)),
            }
        }
        if bases.is_protocol {
            // Every other base of a protocol must itself be a protocol
            // (CPython raises `TypeError` otherwise); they are the interfaces
            // this one extends.
            for (base_expr, _) in &positional {
                let parent = self
                    .base_class_name(base_expr, scope, class_name_str)
                    .filter(|name| {
                        self.items
                            .get(name)
                            .is_some_and(|id| matches!(self.item_ref(*id), Item::Interface(_)))
                    })
                    .ok_or_else(|| {
                        SmeltError::unsupported(
                            span,
                            format!(
                                "protocol '{class_name_str}': a protocol can only extend other protocols"
                            ),
                        )
                    })?;
                let given = match base_expr {
                    Expr::Subscript(base) => self.type_arguments(&base.slice)?,
                    _ => Vec::new(),
                };
                bases.protocol_parents.push(smelt_hir::InterfaceHeritage { parent: self.intern_name(&parent), args: given });
            }
            return Ok(bases);
        }
        if let Some((Expr::Subscript(base), None)) = positional.first() {
            bases.base_args = self.type_arguments(&base.slice)?;
        }
        bases.base = match positional.as_slice() {
            [] => None,
            [(_, Some(StdlibName::Enum))] => {
                bases.enum_base = Some(EnumBase::Enum);
                None
            }
            [(_, Some(StdlibName::IntEnum))] => {
                bases.enum_base = Some(EnumBase::IntEnum);
                None
            }
            [(_, Some(StdlibName::StrEnum))] => {
                bases.enum_base = Some(EnumBase::StrEnum);
                None
            }
            [(Expr::Name(data), None), (_, Some(StdlibName::Enum))] if matches!(data.id.as_str(), "int" | "str") && !self.items.contains_key(data.id.as_str()) => {
                let also = if data.id.as_str() == "int" { smelt_hir::PyEnumData::Int } else { smelt_hir::PyEnumData::Str };
                bases.enum_base = Some(EnumBase::Mixed(also));
                None
            }
            [(base_expr, denoted)] => {
                if materialized.is_none() {
                    let resolution = self
                        .bindings
                        .resolve(ruff_python_ast::helpers::map_subscript(base_expr), scope);
                    if let Some(framework) = resolution
                        .as_ref()
                        .and_then(|found| found.qualified_name())
                        .and_then(crate::package_shims::unsupported_framework_base)
                    {
                        return Err(SmeltError::unsupported_framework_base(
                            span,
                            class_name_str,
                            framework,
                        ));
                    }
                }
                // A modeled standard-library base is recorded under its own
                // name whatever its spelling; any other base keeps the bare
                // name it is spelled with.
                let base_name = denoted.map_or_else(
                    || self.base_class_name(base_expr, scope, class_name_str),
                    |name| Some(name.name().to_owned()),
                );
                match base_name {
                    Some(name) => Some(self.intern_name(&name)),
                    None => {
                        return Err(SmeltError::unsupported(
                            span,
                            format!(
                                "class '{class_name_str}': complex base class expression not supported"
                            ),
                        ));
                    }
                }
            }
            several => {
                // Multiple inheritance: every base is a program class
                // (`docs/design/python-multiple-inheritance.md`).
                let mut symbols = Vec::with_capacity(several.len());
                for (base_expr, denoted) in several {
                    let resolved = denoted
                        .is_none()
                        .then(|| self.base_class_name(base_expr, scope, class_name_str))
                        .flatten()
                        .filter(|_| matches!(base_expr, Expr::Name(_) | Expr::Attribute(_)));
                    let Some(name) = resolved else {
                        return Err(SmeltError::no_multiple_inheritance(
                            span,
                            class_name_str,
                            "needs every base to be a plain class name",
                        ));
                    };
                    symbols.push(self.intern_name(&name));
                }
                let own = self.intern_name(class_name_str);
                self.validate_multiple_bases(class_name_str, own, &symbols, span)?;
                bases.extra_bases = symbols.split_off(1);
                symbols.pop()
            }
        };
        Ok(bases)
    }

    /// The class name a non-modeled base class expression refers to.
    ///
    /// A subscripted base (`Base[int]`) names its subscripted value. A bare
    /// name is the class name itself. A dotted base (`pkg.mod.Base`,
    /// `unittest.TestCase`) is resolved through the module's bindings, the
    /// way the class statement evaluates it: when every reaching binding
    /// agrees that the chain denotes the imported definition `q`, the base is
    /// the definition `q` names, recorded under its own name (the last
    /// segment of `q`) exactly as `from pkg.mod import Base` records it. The
    /// spelling's own prefix is never trusted: a chain whose head is not an
    /// import (a local value, or a name bound differently on different
    /// paths) has no single qualified meaning and yields `None`.
    ///
    /// For a nested class statement, `class_name` is its qualified name: a bare
    /// base naming an earlier sibling nested class (`class Child(Base)` next
    /// to `class Base` in the same body) denotes that sibling, which the body
    /// bound, and keeps the sibling's qualified name.
    fn base_class_name(
        &self,
        base_expr: &Expr,
        scope: EvalScope,
        class_name: &str,
    ) -> Option<String> {
        let base_value = ruff_python_ast::helpers::map_subscript(base_expr);
        match base_value {
            Expr::Name(name) => {
                let sibling = class_name
                    .rsplit_once('.')
                    .map(|(enclosing, _)| format!("{enclosing}.{}", name.id))
                    .filter(|sibling| {
                        self.items
                            .get(sibling)
                            .is_some_and(|id| matches!(self.item_ref(*id), Item::Class(_)))
                    });
                // `from shop import Order as Base` binds the class to another
                // name than its own.
                let imported = || match self.item_ref(*self.items.get(name.id.as_str())?) {
                    Item::Class(class) => self.ctx.krate.symbols.get(class.name).map(str::to_owned),
                    _ => None,
                };
                Some(sibling.or_else(imported).unwrap_or_else(|| name.id.as_str().to_owned()))
            }
            Expr::Attribute(_) => {
                if let Some(nested) = self.nested_class_path(base_value) {
                    return self.class_spelled(&nested);
                }
                let resolution = self.bindings.resolve(base_value, scope)?;
                let qualified = resolution.qualified_name()?;
                let (_, name) = qualified.rsplit_once('.')?;
                Some(name.to_owned())
            }
            _ => None,
        }
    }

    /// The qualified name of the hoisted nested class an attribute chain
    /// names (`Outer.Inner`, `Outer.Mid.Inner`), if it names one.
    ///
    /// Only nested classes are lowered under a dotted name (see
    /// [`Self::class_def_named`]), so a chain whose dotted spelling is a class
    /// item's name denotes that class, provided its head really is the
    /// module-level class: a local variable spelled like the class shadows
    /// it, and then the chain is an ordinary attribute read.
    fn nested_class_path(&self, expr: &Expr) -> Option<String> {
        let Expr::Attribute(attribute) = expr else {
            return None;
        };
        self.nested_class_item(attribute)?;
        dotted_name(expr)
    }

    /// The class of [`Self::nested_class_path`].
    fn nested_class_item(&self, attribute: &ruff_python_ast::ExprAttribute) -> Option<ItemId> {
        let path = format!("{}.{}", dotted_name(&attribute.value)?, attribute.attr);
        let (head, _) = path.split_once('.')?;
        if self.scope.locals.contains_key(head) {
            return None;
        }
        let item = *self.items.get(&path)?;
        matches!(self.item_ref(item), Item::Class(_)).then_some(item)
    }

    /// The qualified name of the nested class an annotation names. The class
    /// may be one the program declares further on, or in a module lowered later.
    fn annotated_nested_class(&self, annotation: &Expr) -> Option<String> {
        self.nested_class_path(annotation)
            .and_then(|path| self.class_spelled(&path))
            .or_else(|| dotted_name(annotation).filter(|path| self.program_classes.declares(path)))
    }

    /// The class that an attribute chain names: `Outer.Inner`, or the class
    /// `Order` of another module (`shop.Order`).
    fn attribute_class(&self, expr: &Expr) -> Option<String> {
        let Expr::Attribute(attribute) = expr else {
            return None;
        };
        match self.item_ref(self.module_member_item(attribute)?) {
            Item::Class(class) => self.ctx.krate.symbols.get(class.name).map(ToOwned::to_owned),
            _ => None,
        }
    }

    /// Resolve a definition-time expression evaluated in `scope` to the
    /// modeled standard-library definition it denotes.
    ///
    /// Returns `Ok(None)` when `expr` is not a name or attribute chain, or
    /// when no binding that can reach it denotes a modeled definition. When
    /// only some reaching bindings do (a conditional or star import), the
    /// class would lower differently depending on which one runs, so this
    /// reports [`SmeltError::ambiguous_binding`] instead of guessing. `owner`
    /// names the class or method for that diagnostic.
    fn denoted_stdlib_name(
        &self,
        expr: &Expr,
        scope: EvalScope,
        owner: &str,
    ) -> Result<Option<StdlibName>, SmeltError> {
        let Some(resolution) = self.bindings.resolve(expr, scope) else {
            return Ok(None);
        };
        match resolution.stdlib() {
            StdlibMatch::Exact(name) => Ok(Some(name)),
            StdlibMatch::NotStdlib => Ok(None),
            StdlibMatch::Ambiguous => Err(SmeltError::ambiguous_binding(
                self.span(expr.range()),
                owner,
                &dotted_name(expr).unwrap_or_default(),
                &resolution.describe(),
            )),
        }
    }

    /// Register the class item stub then walk the class body, collecting fields,
    /// constructor, methods, enum members, and abstract-method signatures.
    ///
    /// `kind` may be promoted to [`ClassKind::Abstract`] when an
    /// `@abstractmethod` is encountered.
    #[expect(
        clippy::too_many_arguments,
        reason = "class body lowering needs the parsed class, resolved class state, and HIR output"
    )]
    fn lower_class_body(
        &mut self,
        written: &StmtClassDef,
        materialized: Option<&smelt_specialize::ClassDefinition>,
        target: &MaterializedClassTarget<'_>,
        bases: ProgramBases,
        type_params: &[TypeParamDef],
        enum_base: Option<EnumBase>,
        kind: &mut ClassKind,
        hir_module: &mut Module,
    ) -> Result<(ClassBodyLowering, ItemId), SmeltError> {
        let ProgramBases { base, base_args, extra_bases } = bases;
        let is_enum = enum_base.is_some();
        let class_name_str = target.name;
        let class_sym = target.symbol;
        let class_ty = target.ty;
        let span = target.span;
        let mut fields: Vec<Field> = Vec::new();
        let mut constructor_id: Option<ItemId> = None;
        let mut method_ids: Vec<ItemId> = Vec::new();
        let mut static_methods: Vec<ItemId> = Vec::new();
        let class_item_id = self.ctx.krate.push_item(Item::Class(Box::new(Class {
            name: class_sym,
            span,
            kind: kind.clone(),
            type_params: type_params.to_vec(),
            base,
            base_args: base_args.clone(),
            fields: Vec::new(),
            static_fields: Vec::new(),
            descriptors: Vec::new(),
            constructor: None,
            methods: Vec::new(),
            static_methods: Vec::new(),
            abstract_methods: Vec::new(),
            implements: vec![],
            protocols: Vec::new(),
            extra_bases: extra_bases.clone(),
            statics_of: None,
            own_methods: Vec::new(),
        })));
        self.items.insert(class_name_str.to_owned(), class_item_id);
        self.type_aliases.insert("Self".to_owned(), TypeAliasDef::of(class_ty));
        let built = if enum_base == Some(EnumBase::IntEnum) { self.with_member_constructor(written)? } else { None };
        let constructed = built.as_ref().unwrap_or(written);
        let copied = self.with_class_method_copies(constructed, class_name_str, class_ty);
        let compared = self.with_equality_methods(copied.as_ref().unwrap_or(constructed), class_name_str, class_ty)?;
        let equal = compared.or(copied);
        let ordered = self.with_order_methods(equal.as_ref().unwrap_or(constructed), class_name_str, class_ty)?;
        let extended = ordered.or(equal);
        let hashed = self.with_hash_method(extended.as_ref().unwrap_or(constructed), class_name_str)?;
        let class = hashed.as_ref().or(extended.as_ref()).or(built.as_ref()).unwrap_or(written);
        let method_init = self.has_method_init(class_name_str);
        // Pre-register every method's `ItemId` so a body can call siblings
        // declared later in the class (`self.helper()`, `cls.helper()`).
        let method_slots =
            self.reserve_class_method_slots(class, class_name_str, class_sym, materialized.is_some())?;
        let foreign = self.reserve_foreign_copies(class_name_str, class_sym);
        if base.is_some() {
            let aliases = self.reserve_super_method_aliases(class_name_str, class_sym)?;
            hir_module.items.extend(aliases.iter().copied());
            method_ids.extend(aliases);
        }
        let definer_aliases = self.reserve_super_call_aliases(class_name_str, class_sym, class_ty, span);
        hir_module.items.extend(definer_aliases.iter().copied());
        method_ids.extend(definer_aliases);
        let mut abstract_methods = Vec::new();
        let mut property_descriptors = Vec::new();

        // Instance fields Python declares by assignment in a method rather
        // than by a class-level annotation (`lowering/stored_attributes.rs`). Seeded before the body walk so that
        // every method lowered below sees them.
        let initial = self.implicit_constructor_fields(class, class_name_str)?;
        for declared in self.attributes_of_stores(class, class_name_str, initial) {
            let field = self.kept_field(class_name_str, &declared);
            self.class_fields
                .entry(class_name_str.to_owned())
                .or_default()
                .push(field.clone());
            fields.push(field);
        }

        if self.is_exception_root(class_name_str) {
            let synthesized = self.exception_root_members(class, target, &mut fields)?;
            hir_module.items.extend(synthesized.iter().copied());
            method_ids.extend(synthesized);
        }

        // Class variables are registered on the class item before any method
        // body is lowered, so `Class.NAME` / `self.NAME` in a method resolve.
        if !is_enum {
            let descriptors = materialized.map_or_default(|definition| definition.descriptors.iter().map(|descriptor| descriptor.name.clone()).collect::<HashSet<_>>());
            fields.extend(self.class_variables(class, class_item_id, &descriptors, hir_module)?);
        }
        let lookups = self.class_lookup_methods(class, (class_sym, class_ty), class_item_id, span)?;
        hir_module.items.extend(lookups.iter().copied());
        method_ids.extend(lookups);
        let class_calls = self.reserve_class_calls((class_name_str, class_sym), class_item_id, span);
        hir_module.items.extend(class_calls.iter().map(|(item, _)| *item));
        method_ids.extend(class_calls.iter().map(|(item, _)| *item));
        let mut static_fields_out = match self.item_ref(class_item_id) {
            Item::Class(item) => item.static_fields.clone(),
            _ => Vec::new(),
        };
        // An `Enum`'s members, fields, constructor and text methods
        // (`lowering/enums.rs`).
        if let Some(kind_of_enum) = enum_base {
            let parts = self.lower_enum_parts(class, target, kind_of_enum)?;
            fields.extend(parts.fields);
            static_fields_out.extend(parts.static_fields);
            constructor_id = parts.constructor;
            hir_module.items.extend(parts.constructor);
            hir_module.items.extend(parts.methods.iter().copied());
            method_ids.extend(parts.methods);
        }
        self.set_class_static_fields(class_item_id, static_fields_out.clone());

        for (place, body_stmt) in class.body.iter().enumerate() {
            match body_stmt {
                Stmt::AnnAssign(ann) => {
                    let Expr::Name(target_name) = ann.target.as_ref() else {
                        return Err(SmeltError::unsupported(
                            self.span(ann.range),
                            "class field target must be a simple name",
                        ));
                    };
                    // A value for the constructor alone, or a mark: no attribute.
                    if matches!(kind, ClassKind::DataclassLike { .. })
                        && (self.init_only_type(&ann.annotation).is_some() || self.names_dataclasses(&ann.annotation, "KW_ONLY"))
                    {
                        continue;
                    }
                    let field_name_str = target_name.id.as_str();
                    let field_sym = self.intern_name(field_name_str);
                    let class_variable = static_fields_out.iter().find(|variable| variable.name == field_sym);
                    // One the program stores through a class alone is no field.
                    if class_variable.is_some()
                        && self.program_classes.is_live(class_name_str, field_name_str)
                        && !self.program_classes.is_stored_on_an_instance(class_name_str, field_name_str)
                    {
                        continue;
                    }
                    let field_ty = match class_variable {
                        Some(variable) => variable.ty,
                        None => self.annotation_to_hir(class_attribute_type(&ann.annotation).unwrap_or(&ann.annotation))?,
                    };
                    // A Python data field is optional when its annotation lowers to
                    // `Optional[T]` / `T | None`. Those spellings already intern a
                    // `Type::Optional`, which is what Rust codegen turns into
                    // `Option<T>`; recording the flag here keeps the HIR field
                    // metadata honest so downstream shape checks (interface
                    // satisfaction, dynamic-field wrapping) see the same optionality
                    // TypeScript class fields carry for the `?` spelling.
                    let field_optional = matches!(
                        self.ctx.krate.types.get(field_ty),
                        Some(Type::Optional(..))
                    );
                    let declared = Field {
                        name: field_sym,
                        ty: field_ty,
                        visibility: Visibility::Public,
                        optional: field_optional,
                        span: self.span(ann.range),
                    };
                    let field = self.kept_field(class_name_str, &declared);
                    if !self.declares_field_of(class_name_str, field_sym) {
                        self.class_fields
                            .entry(class_name_str.to_owned())
                            .or_default()
                            .push(field.clone());
                    }
                    fields.push(field);
                }
                // Already lowered as the members (`lower_enum_parts`).
                Stmt::Assign(_) if is_enum => {}
                // Class-body dunder metadata (`__slots__`, `__match_args__`)
                // configures `CPython`'s attribute storage and structural-pattern
                // machinery. It declares no class variable: Smelt derives both
                // from the class's own lowered shape, exactly as `__all__` is
                // skipped at module level.
                Stmt::Assign(assign) if is_class_metadata_assignment(assign) => {
                    if let [Expr::Name(metadata_name)] = assign.targets.as_slice()
                        && metadata_name.id.as_str() == "__match_args__"
                    {
                        let names = match assign.value.as_ref() {
                            Expr::Tuple(tuple) => tuple
                                .elts
                                .iter()
                                .map(|elt| match elt {
                                    Expr::StringLiteral(name) => Some(name.value.to_str().to_owned()),
                                    _ => None,
                                })
                                .collect::<Option<Vec<_>>>(),
                            _ => None,
                        }
                        .ok_or_else(|| {
                            SmeltError::unsupported(
                                self.span(assign.range),
                                "`__match_args__` must be a tuple of attribute-name strings",
                            )
                        })?;
                        self.class_match_args.insert(class_sym, names);
                    }
                }
                // A bare `NAME = <literal>` in a non-enum class body declares a
                // class variable, already lowered by `class_variables` above.
                Stmt::Assign(_) => {}
                Stmt::FunctionDef(source_func) => {
                    if materialized.is_some()
                        && matches!(source_func.name.as_str(), "__init_subclass__" | "__set_name__")
                    {
                        continue;
                    }
                    // An `@abstractmethod` is declared abstract (the class
                    // cannot be constructed) and is also an ordinary method:
                    // Python gives it a body a subclass reaches through
                    // `super()`, and a call through the abstract class
                    // dispatches to the subclass's override like any
                    // overridden method. A stub body (`...`, `pass`, a
                    // docstring) is never reached that way and lowers as
                    // `raise NotImplementedError`.
                    let stubbed;
                    let func = if self.is_abstractmethod(class, source_func)? {
                        *kind = ClassKind::Abstract;
                        abstract_methods.push(self.abstract_method_sig(source_func)?);
                        stubbed = self.abstract_method_with_body(class, source_func)?;
                        &stubbed
                    } else {
                        source_func
                    };
                    let method_name = func.name.as_str();
                    // A slot pre-reserved by `reserve_class_method_slots` is
                    // overwritten in place so forward references resolved during
                    // an earlier sibling body keep a valid `ItemId`.
                    let reserved_slot = method_slots.get(&place).copied();
                    if Self::is_staticmethod(func) {
                        let mid = self.class_method_with_receiver(
                            class_name_str,
                            class_sym,
                            class_ty,
                            func,
                            true,
                            reserved_slot,
                        )?;
                        static_methods.push(mid);
                        hir_module.items.push(mid);
                        continue;
                    }
                    // Where `__init__` is an ordinary method the constructor
                    // calls it, so `super()` chains reach it along the
                    // instance's MRO.
                    if method_name == "__init__" && !method_init {
                        let mid = self.class_method(class_name_str, class_sym, class_ty, func)?;
                        if self
                            .exception_constructors
                            .get(class_name_str)
                            .is_some_and(|constructor| constructor.keeps_args)
                        {
                            self.add_exception_args_param(mid, class_ty, self.span(func.range))?;
                        }
                        constructor_id = Some(mid);
                        hir_module.items.push(mid);
                    } else {
                        // Both instance methods and `@classmethod`s take the
                        // body-lowering path with `is_static = false` so the
                        // implicit `self`/`cls` local is created. A classmethod
                        // then dispatches receiver-free (its `owner` becomes
                        // `ClassStaticMethod`), so it is bookkept as a static
                        // method and registered in `class_static_methods`.
                        // A source `@property` getter lowers as an ordinary
                        // instance method *and* registers a read-only descriptor,
                        // so `obj.name` reads resolve to the getter's return type
                        // and codegen emits the `obj.name()` call.
                        let is_property = self.is_property_getter(func);
                        let is_classmethod = self.is_classmethod(func)?;
                        let mid = match self.class_method_with_receiver(
                            class_name_str,
                            class_sym,
                            class_ty,
                            func,
                            false,
                            reserved_slot,
                        ) {
                            Ok(item) => item,
                            Err(error) if self.defer_method_signature(class_name_str, method_name, &error) => {
                                // Only the standalone signature failed. A concrete
                                // call can still type the method as a function
                                // with its receiver as the first argument.
                                if let Some(methods) = self.class_methods.get_mut(class_name_str) {
                                    methods.remove(method_name);
                                }
                                continue;
                            }
                            Err(error) => return Err(error),
                        };
                        self.rename_materialized_descriptor_callable(class_name_str, func, mid)?;
                        if is_property {
                            let descriptor = self.property_descriptor(func, mid)?;
                            property_descriptors.push(descriptor);
                        }
                        if is_classmethod {
                            static_methods.push(mid);
                            self.class_static_methods
                                .entry(class_name_str.to_owned())
                                .or_default()
                                .insert(method_name.to_owned(), mid);
                        } else {
                            method_ids.push(mid);
                            self.class_methods
                                .entry(class_name_str.to_owned())
                                .or_default()
                                .insert(method_name.to_owned(), mid);
                        }
                        hir_module.items.push(mid);
                    }
                }
                Stmt::Pass(_) => {}
                // Already hoisted to a module-level type by `class_def_named`.
                Stmt::ClassDef(_) => {}
                // A bare expression statement in a class body carries no runtime
                // member. Two shapes are accepted as no-ops (matching how `pass`
                // is skipped): a docstring (`"""..."""`) and an ellipsis body
                // (`...`), the latter being the common Protocol/stub placeholder.
                // Any other bare expression would have an observable effect that
                // the class model cannot represent, so it stays rejected.
                Stmt::Expr(e) => {
                    if !matches!(
                        e.value.as_ref(),
                        Expr::StringLiteral(_) | Expr::EllipsisLiteral(_)
                    ) {
                        return Err(SmeltError::unsupported(
                            self.span(e.range),
                            format!("class '{class_name_str}': unsupported class body statement"),
                        ));
                    }
                }
                Stmt::Return(_)
                | Stmt::Delete(_)
                | Stmt::TypeAlias(_)
                | Stmt::AugAssign(_)
                | Stmt::For(_)
                | Stmt::While(_)
                | Stmt::If(_)
                | Stmt::With(_)
                | Stmt::Match(_)
                | Stmt::Raise(_)
                | Stmt::Try(_)
                | Stmt::Assert(_)
                | Stmt::Import(_)
                | Stmt::ImportFrom(_)
                | Stmt::Global(_)
                | Stmt::Nonlocal(_)
                | Stmt::Break(_)
                | Stmt::Continue(_)
                | Stmt::IpyEscapeCommand(_) => {
                    return Err(SmeltError::unsupported(
                        self.span(body_stmt.range()),
                        format!(
                            "class '{class_name_str}': unsupported class body statement '{}'",
                            stmt_kind_name(body_stmt)
                        ),
                    ));
                }
            }
        }
        let foreign_methods = self.lower_foreign_copies(foreign, target)?;
        hir_module.items.extend(foreign_methods.iter().copied());
        static_methods.extend(foreign_methods);
        self.finish_class_calls(&class_calls, class_ty, span);

        Ok((
            ClassBodyLowering {
                fields,
                constructor_id,
                method_ids,
                static_methods,
                static_fields_out,
                abstract_methods,
                property_descriptors,
                base_args,
                extra_bases,
            },
            class_item_id,
        ))
    }

    /// Merge materialized descriptors/methods, synthesize the constructor, record
    /// enum members, and write the finished class item back into its slot.
    #[expect(
        clippy::too_many_arguments,
        reason = "final class assembly threads all accumulated class-definition phase outputs"
    )]
    fn finalize_class_definition(
        &mut self,
        class: &StmtClassDef,
        materialized: Option<&smelt_specialize::ClassDefinition>,
        target: &MaterializedClassTarget<'_>,
        module: &ModModule,
        base: Option<Symbol>,
        type_params: Vec<TypeParamDef>,
        mut kind: ClassKind,
        lowered: &mut ClassBodyLowering,
        class_item_id: ItemId,
        hir_module: &mut Module,
    ) -> Result<(), SmeltError> {
        let class_name_str = target.name;
        let class_sym = target.symbol;
        let class_ty = target.ty;
        let span = target.span;
        let fields = &mut lowered.fields;
        let method_ids = &mut lowered.method_ids;
        let mut constructor_id = lowered.constructor_id;

        let mut descriptors = std::mem::take(&mut lowered.property_descriptors);
        descriptors.extend(if let Some(manifest_class) = materialized {
            self.merge_materialized_class_fields(class, class_name_str, manifest_class, fields, span);
            self.lower_materialized_descriptors(manifest_class, span)?
        } else {
            Vec::new()
        });
        let descriptor_names = descriptors
            .iter()
            .map(|descriptor| descriptor.name)
            .collect::<HashSet<_>>();
        fields.retain(|field| {
            if !descriptor_names.contains(&field.name) {
                return true;
            }
            descriptors
                .iter()
                .find(|descriptor| descriptor.name == field.name)
                .is_some_and(|descriptor| {
                    !descriptor.data_descriptor
                        && Self::constructor_assigns_instance_field(class, field.name, self)
                })
        });
        if let Some(manifest_class) = materialized {
            let generated = self.lower_materialized_class_methods(
                &MaterializedClassTarget {
                    name: class_name_str,
                    symbol: class_sym,
                    ty: class_ty,
                    span,
                },
                class,
                manifest_class,
                module,
            )?;
            hir_module.items.extend(generated.iter().copied());
            method_ids.extend(generated);
        }

        let overrides = self.property_overrides((class_sym, class_ty), (&descriptors, &*fields), span)?;
        method_ids.extend(&overrides);
        hir_module.items.extend(overrides);

        // `@dataclass` generates `__init__` and `__repr__` unless the class has
        // its own.
        let members = match kind {
            ClassKind::DataclassLike { .. } => Some(self.dataclass_members(class, class_sym, fields)?),
            _ => None,
        };
        if let Some(taken) = members.as_ref().filter(|_| !writes_init(class)) {
            let generated = self.synthesize_dataclass_init((class_sym, class_ty), taken, span)?;
            hir_module.items.push(generated);
            let init_id = if self.has_method_init(class_name_str) {
                method_ids.push(generated);
                self.class_methods.entry(class_name_str.to_owned()).or_default().insert("__init__".to_owned(), generated);
                let constructor = self.synthesize_method_init_constructor(class_sym, class_ty, generated, span)?;
                hir_module.items.push(constructor);
                constructor
            } else {
                generated
            };
            constructor_id = Some(init_id);
        } else if self.has_method_init(class_name_str) {
            // `__init__` is a method here: the constructor runs the one the
            // class's MRO resolves (`object.__init__` when none does).
            let init = method_ids
                .iter()
                .copied()
                .find(|id| {
                    matches!(self.item_ref(*id), Item::Function(function)
                        if self.ctx.krate.symbols.source(function.name) == Some("__init__"))
                })
                .or_else(|| {
                    self.class_mro(class_sym)
                        .into_iter()
                        .skip(1)
                        .find_map(|ancestor| self.own_method_named(ancestor, "__init__"))
                });
            let init_id = match init {
                Some(resolved_init) => {
                    let constructor = self.synthesize_method_init_constructor(class_sym, class_ty, resolved_init, span)?;
                    if self.exception_constructors.get(class_name_str).is_some_and(|found| found.keeps_args) {
                        self.add_exception_args_param(constructor, class_ty, span)?;
                    }
                    constructor
                }
                None if self.exception_classes.contains_key(class_name_str) => self.synthesize_exception_root_init(class_sym, class_ty, span)?,
                None => self.synthesize_default_init(class_sym, class_ty, span)?,
            };
            constructor_id = Some(init_id);
            hir_module.items.push(init_id);
        } else if constructor_id.is_none() {
            // Python inherits `__init__` when a subclass does not declare one.
            // Preserve that signature and initialization under Smelt's flattened
            // class layout rather than silently replacing it with `new()`.
            let init_id = if self.is_exception_root(class_name_str) {
                self.synthesize_exception_root_init(class_sym, class_ty, span)?
            } else if let Some(base_sym) = base.filter(|symbol| {
                self.ctx.krate.items.iter().any(|item| {
                    matches!(item, Item::Class(found) if found.name == *symbol
                        && found.constructor.is_some_and(|ctor| !self.constructor_does_nothing(ctor)))
                })
            }) {
                self.synthesize_inherited_init(class_sym, class_ty, base_sym, span)?
            } else {
                self.synthesize_default_init(class_sym, class_ty, span)?
            };
            constructor_id = Some(init_id);
            hir_module.items.push(init_id);
        }
        if let Some(shown) = members {
            if let ClassKind::DataclassLike { compared, .. } = &mut kind {
                *compared = generates_equality(class).then(|| compared_members(&shown));
            }
            let has_repr = self
                .class_methods
                .get(class_name_str)
                .is_some_and(|methods| methods.contains_key("__repr__"));
            self.repr_being_written = Some(class_sym);
            let written = if has_repr { None } else { self.synthesize_dataclass_repr((class_sym, class_ty), &shown, span)? };
            self.repr_being_written = None;
            if let Some(repr_id) = written {
                method_ids.push(repr_id);
                hir_module.items.push(repr_id);
                self.class_methods
                    .entry(class_name_str.to_owned())
                    .or_default()
                    .insert("__repr__".to_owned(), repr_id);
            }
        }
        let mut protocols = self.python_class_protocols(method_ids)?;
        if self.has_object_text(class_ty) {
            let written = self.program_classes.distinct_classes().qualified_name(class_name_str);
            let name = format!("{}.{written}", self.module_name());
            protocols.push(ClassProtocol::ObjectRepr { name: self.intern_synthesized_name(&name) });
        }
        protocols.extend(self.equality_protocol(class_name_str, class_ty));
        protocols.extend(self.hash_protocol(class_name_str, class_ty));
        protocols.extend(self.exception_class_protocol(class_name_str, span)?);
        protocols.extend(self.typed_dict_protocol(class_sym, class_name_str));
        protocols.extend(self.ctx.enum_classes.get(class_name_str).map(|found| ClassProtocol::PyEnum { also: found.also }));
        let class_item = Item::Class(Box::new(Class {
            name: class_sym,
            span,
            kind,
            type_params,
            base,
            base_args: std::mem::take(&mut lowered.base_args),
            fields: std::mem::take(fields),
            static_fields: std::mem::take(&mut lowered.static_fields_out),
            descriptors,
            constructor: constructor_id,
            methods: std::mem::take(method_ids),
            static_methods: std::mem::take(&mut lowered.static_methods),
            abstract_methods: std::mem::take(&mut lowered.abstract_methods),
            implements: vec![],
            protocols,
            extra_bases: std::mem::take(&mut lowered.extra_bases),
            statics_of: None,
            own_methods: Vec::new(),
        }));
        let class_index = usize::try_from(class_item_id.0).map_err(|err| {
            SmeltError::unsupported(
                span,
                format!("internal error: class item id does not fit in usize: {err}"),
            )
        })?;
        if let Some(slot) = self.ctx.krate.items.get_mut(class_index) {
            *slot = class_item;
        }
        self.exports
            .insert(class_name_str.to_owned(), class_item_id);
        hir_module.items.push(class_item_id);

        Ok(())
    }

    /// Collect instance fields assigned by `__init__` or `__new__`, rather than
    /// declared by a class-level annotation.
    ///
    /// Python has no requirement that an instance field be annotated in the
    /// class body; the idiomatic declaration is the constructor assignment
    /// itself:
    ///
    /// ```python
    /// class B:
    ///     def __init__(self, inner: A) -> None:
    ///         self.inner = inner      # <- this *is* the declaration
    /// ```
    ///
    /// Without this pass such a class lowers with an empty field list, so later
    /// reads cannot recover the field's concrete type for method dispatch or
    /// typed function arguments.
    ///
    /// The rule is general, not a per-shape special case: a constructor
    /// parameter (or an explicitly annotated constructor assignment) bound to
    /// an instance field declares that field with the parameter type. Two kinds
    /// of assignment carry a type precise enough to declare a field:
    ///
    /// * `<instance>.<name>: T = <value>` — the annotation states the field type;
    /// * `<instance>.<name> = <param>` — the field takes the parameter's type, which
    ///   is the source annotation when present and otherwise `ty`'s resolved
    ///   type for that parameter.
    ///
    /// Values whose type is knowable without lowering a body are also accepted:
    /// a reference to an `__init__` parameter, a scalar literal, and a call to a
    /// class already registered in this module (see `constructor_value_type`).
    /// Anything else (a computed value, an operator expression, a call to an
    /// unregistered callee) is left alone: inferring it would need the
    /// constructor body lowered, which has
    /// not happened yet at this point, and guessing would be worse than the
    /// status quo. Names already declared by a class-level annotation are
    /// skipped so the explicit declaration always wins, and only the *first*
    /// assignment to a name is taken so a later re-assignment cannot silently
    /// redeclare the field with a different type.
    ///
    /// Only top-level initializer statements are scanned. For `__new__`, an
    /// attribute receiver is recognized as the new instance when the function
    /// returns that local. A field assigned inside a branch has no single
    /// obvious type and stays out.
    fn implicit_constructor_fields(
        &mut self,
        class: &StmtClassDef,
        class_name: &str,
    ) -> Result<Vec<Field>, SmeltError> {
        let initializers = class.body.iter().filter_map(|statement| match statement {
            Stmt::FunctionDef(function)
                if matches!(function.name.as_str(), "__init__" | "__new__") =>
            {
                Some(function)
            }
            _ => None,
        });

        // Names the class body already declares with an annotation. This pass
        // runs before the body walk that lowers them (methods below need the
        // fields in place), so the names are read straight off the AST rather
        // than from the not-yet-populated field list.
        let annotated: HashSet<&str> = class
            .body
            .iter()
            .filter_map(|statement| match statement {
                Stmt::AnnAssign(assign) => match assign.target.as_ref() {
                    Expr::Name(target) => Some(target.id.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect();

        // Class variables by name, with their literal's type: an instance
        // attribute `__init__` binds over one of them shadows it, and takes
        // its type when the assigned value's own type is not knowable here.
        let mut class_variable_types: HashMap<&str, TypeId> = HashMap::new();
        for statement in &class.body {
            if let Stmt::Assign(assign) = statement
                && let [Expr::Name(target)] = assign.targets.as_slice()
                && let Some((_, ty)) = self.class_var_literal(assign.value.as_ref())?
            {
                class_variable_types.insert(target.id.as_str(), ty);
            }
        }

        let mut collected: Vec<Field> = Vec::new();
        let mut writes = None;
        for initializer in initializers {
            // Parameter name -> declared type, skipping `self` / `cls`.
            let mut param_types: HashMap<&str, TypeId> = HashMap::new();
            for param_with_default in initializer.parameters.iter_non_variadic_params().skip(1) {
                let param = &param_with_default.parameter;
                let param_ty = match param.annotation.as_deref() {
                    Some(annotation) => self.annotation_to_hir(annotation)?,
                    None => self.unannotated_param_ty(param, param_with_default.default.as_deref()),
                };
                param_types.insert(param.name.as_str(), param_ty);
            }

            // `__init__` mutates its first parameter. `__new__` commonly
            // constructs a local and returns it; that returned local is the
            // instance whose assignments declare fields.
            let mut receivers: HashSet<&str> = HashSet::new();
            if initializer.name.as_str() == "__init__"
                && let Some(first) = initializer.parameters.iter_non_variadic_params().next()
            {
                receivers.insert(first.parameter.name.as_str());
            }
            if initializer.name.as_str() == "__new__" {
                receivers.extend(initializer.body.iter().filter_map(|statement| match statement {
                    Stmt::Return(ret) => match ret.value.as_deref() {
                        Some(Expr::Name(name)) => Some(name.id.as_str()),
                        _ => None,
                    },
                    _ => None,
                }));
            }

            for statement in &constructor_statements(initializer) {
                let Some((field_name, field_ty, target)) = self.constructor_field_declaration(
                    statement,
                    &receivers,
                    &param_types,
                    class,
                    &mut writes,
                    &class_variable_types,
                )?
                else {
                    continue;
                };
                // One a property stores is no field.
                if annotated.contains(field_name.as_str()) || self.program_classes.has_property(class_name, &field_name) {
                    continue;
                }
                let field_sym = self.intern_name(&field_name);
                if collected.iter().any(|field| field.name == field_sym) {
                    continue;
                }
                let optional = matches!(
                    self.ctx.krate.types.get(field_ty),
                    Some(Type::Optional(..))
                );
                collected.push(Field {
                    name: field_sym,
                    ty: field_ty,
                    visibility: Visibility::Public,
                    optional,
                    span: self.span(target),
                });
            }
        }
        Ok(collected)
    }

    /// Read one initializer statement as an instance-field declaration.
    ///
    /// Returns the field name, its type and where it is stored for the two typed assignment shapes
    /// described on [`Self::implicit_constructor_fields`], and `None` for any
    /// statement that does not declare a field with a knowable type. An
    /// attribute shadowing a class variable has that variable's type when the
    /// value's own is not knowable before lowering, and `self.x = Class.var`
    /// takes the class variable's type.
    #[expect(clippy::too_many_arguments, reason = "one statement and the facts about its class it is read against")]
    fn constructor_field_declaration(
        &mut self,
        statement: &Stmt,
        receivers: &HashSet<&str>,
        param_types: &HashMap<&str, TypeId>,
        class: &StmtClassDef,
        writes: &mut Option<Puts>,
        class_variable_types: &HashMap<&str, TypeId>,
    ) -> Result<Option<(String, TypeId, TextRange)>, SmeltError> {
        /// `<instance>.<name>` as an assignment target, or `None` otherwise.
        fn self_field_target<'a>(target: &'a Expr, receivers: &HashSet<&str>) -> Option<&'a str> {
            let Expr::Attribute(attribute) = target else {
                return None;
            };
            match attribute.value.as_ref() {
                Expr::Name(receiver) if receivers.contains(receiver.id.as_str()) => {
                    Some(attribute.attr.as_str())
                }
                _ => None,
            }
        }

        match statement {
            // `self.<name>: T = <value>` — the annotation is the declaration.
            Stmt::AnnAssign(assign) => {
                let Some(field_name) = self_field_target(&assign.target, receivers) else {
                    return Ok(None);
                };
                let field_ty = self.annotation_to_hir(&assign.annotation)?;
                Ok(Some((field_name.to_owned(), field_ty, assign.target.range())))
            }
            // `self.<name> = <value>` for a value whose type is knowable
            // without lowering the constructor body.
            Stmt::Assign(assign) => {
                let [target] = assign.targets.as_slice() else {
                    return Ok(None);
                };
                let Some(field_name) = self_field_target(target, receivers) else {
                    return Ok(None);
                };
                // `self.x = Class.var`: a class variable of this class (not
                // registered yet) or of a class lowered before it.
                let class_name = class.name.as_str();
                let class_variable_value = match assign.value.as_ref() {
                    Expr::Attribute(value) => match value.value.as_ref() {
                        Expr::Name(owner) if owner.id.as_str() == class_name => {
                            class_variable_types.get(value.attr.as_str()).copied()
                        }
                        Expr::Name(owner) => self
                            .items
                            .get(owner.id.as_str())
                            .and_then(|item| match self.item_ref(*item) {
                                Item::Class(owner_class) => Some(owner_class.name),
                                _ => None,
                            })
                            .and_then(|class_sym| self.class_variable(class_sym, value.attr.as_str()))
                            .map(|(field, _)| field.ty),
                        _ => None,
                    },
                    _ => None,
                };
                Ok(self
                    .given_value_type(assign.value.as_ref(), target.range(), param_types)
                    .or_else(|| {
                        let kind = self.empty_container(&assign.value)?;
                        let puts = writes.get_or_insert_with(|| field_puts(class)).get(field_name)?;
                        self.filled_type(&kind, &puts.iter().collect::<Vec<_>>(), self.span(assign.value.range()))
                    })
                    .or(class_variable_value)
                    .or_else(|| class_variable_types.get(field_name).copied())
                    .map(|field_ty| (field_name.to_owned(), field_ty, target.range())))
            }
            _ => Ok(None),
        }
    }

    /// The HIR type of a constructor-assigned value, when it is knowable
    /// without lowering the constructor body.
    ///
    /// This pass runs before any method body is lowered, so it cannot ask the
    /// expression lowerer for a type. These value shapes carry one anyway:
    ///
    /// * a reference to an `__init__` parameter — the parameter's type;
    /// * a scalar literal (`0`, `1.5`, `"s"`, `True`, `None`);
    /// * arithmetic over scalar parameters and literals;
    /// * a constructor call for a class already registered in this module —
    ///   `self.inner = Inner()` — which yields that class's type.
    ///
    /// Anything else (a call result, an empty container
    /// with no element type) returns `None` and simply does not declare a
    /// field; guessing would be worse than leaving it undeclared.
    fn constructor_value_type(
        &mut self,
        value: &Expr,
        param_types: &HashMap<&str, TypeId>,
    ) -> Option<TypeId> {
        match value {
            Expr::BinOp(_) | Expr::UnaryOp(_) => self.field_arithmetic_type(value, param_types),
            Expr::BoolOp(op) if op.op == BoolOp::Or => {
                let [Expr::Name(name), fallback] = op.values.as_slice() else { return None; };
                self.empty_fallback_type(*param_types.get(name.id.as_str())?, fallback)
            }
            Expr::Name(name) => param_types.get(name.id.as_str()).copied(),
            Expr::NumberLiteral(number) => match &number.value {
                Number::Int(_) => Some(self.intern_type(Type::PyInt)),
                Number::Float(_) => Some(self.intern_type(Type::Float)),
                Number::Complex { .. } => None,
            },
            Expr::StringLiteral(_) => Some(self.intern_type(Type::PyStr)),
            Expr::BooleanLiteral(_) => Some(self.intern_type(Type::Bool)),
            Expr::NoneLiteral(_) => Some(self.intern_type(Type::UNDEFINED)),
            // `self.<name> = Klass(..)` — a constructor call for a class this
            // module already registered.
            Expr::Call(call) => self.unlowered_construction_type(call, param_types),
            _ => None,
        }
    }

    /// Reuse expression lowering for a computed field before its method
    /// has a body. Only scalar operands are self-contained here. An object
    /// could dispatch to a method we have yet to declare.
    fn field_arithmetic_type(&mut self, value: &Expr, params: &HashMap<&str, TypeId>) -> Option<TypeId> {
        fn scalar(builder: &ModuleBuilder<'_>, expr: &Expr, params: &HashMap<&str, TypeId>) -> bool {
            match expr {
                Expr::BinOp(op) => scalar(builder, &op.left, params) && scalar(builder, &op.right, params),
                Expr::UnaryOp(op) => scalar(builder, &op.operand, params),
                Expr::Name(name) => matches!(
                    params.get(name.id.as_str()).and_then(|ty| builder.ctx.krate.types.get(*ty)),
                    Some(Type::PyInt | Type::Float | Type::PyStr | Type::Bool)
                ),
                Expr::NumberLiteral(_) | Expr::StringLiteral(_) | Expr::BooleanLiteral(_) => true,
                _ => false,
            }
        }
        if !scalar(self, value, params) {
            return None;
        }
        let span = self.span(value.range());
        self.with_fn_scope(FnKind::Sync, |this| {
            let mut body = Body::new(None, span);
            let mut ordered = params.iter().collect::<Vec<_>>();
            ordered.sort_unstable_by_key(|(name, _)| **name);
            for (name, ty) in ordered {
                this.nested_local(name, *ty, span, &mut body);
            }
            this.supplied_type(value, None, &mut body)
        })
    }

    /// Returns whether `__init__` directly assigns the named instance field.
    fn constructor_assigns_instance_field(
        class: &StmtClassDef,
        field: Symbol,
        builder: &Self,
    ) -> bool {
        let Some(field_name) = builder.ctx.krate.symbols.get(field) else {
            return false;
        };
        class.body.iter().any(|statement| {
            let Stmt::FunctionDef(function) = statement else {
                return false;
            };
            function.name.as_str() == "__init__"
                && function.body.iter().any(|body_statement| {
                    Self::statement_assigns_self_field(body_statement, field_name)
                })
        })
    }

    /// Returns whether one simple statement assigns `self.<field>`.
    fn statement_assigns_self_field(statement: &Stmt, field: &str) -> bool {
        let is_target = |target: &Expr| {
            matches!(
                target,
                Expr::Attribute(attribute)
                    if attribute.attr.as_str() == field
                        && matches!(
                            attribute.value.as_ref(),
                            Expr::Name(receiver) if receiver.id.as_str() == "self"
                        )
            )
        };
        match statement {
            Stmt::Assign(assign) => assign.targets.iter().any(is_target),
            Stmt::AnnAssign(assign) => is_target(&assign.target),
            Stmt::AugAssign(assign) => is_target(&assign.target),
            _ => false,
        }
    }

    /// Return whether a call expression is `ClassName.__new__(...)`.
    fn is_class_dunder_new_call(class_name: &str, call: &ruff_python_ast::ExprCall) -> bool {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return false;
        };
        attr.attr.as_str() == "__new__"
            && matches!(attr.value.as_ref(), Expr::Name(receiver) if receiver.id.as_str() == class_name)
    }

    /// Return whether a method of the module-level `class` is decorated with
    /// `abc.abstractmethod`.
    ///
    /// A method decorator is evaluated in the class body, so a name the class
    /// body has bound before the method shadows the module's import; see
    /// [`EvalScope::ClassBody`].
    fn is_abstractmethod(
        &self,
        class: &StmtClassDef,
        func: &StmtFunctionDef,
    ) -> Result<bool, SmeltError> {
        let scope = EvalScope::ClassBody {
            class_start: class.range.start(),
            at: func.range.start(),
        };
        let owner = format!("method '{}'", func.name);
        for decorator in &func.decorator_list {
            if self.denoted_stdlib_name(&decorator.expression, scope, &owner)?
                == Some(StdlibName::AbstractMethod)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Return whether a method is decorated with `@staticmethod`.
    fn is_staticmethod(func: &StmtFunctionDef) -> bool {
        func.decorator_list
            .iter()
            .any(|decorator| decorator_simple_name(decorator) == Some("staticmethod"))
    }

    /// Convert a class-variable initializer expression to a concrete literal and
    /// its Smelt type, or `None` when it is not a supported literal form.
    fn class_var_literal(
        &mut self,
        expr: &Expr,
    ) -> Result<Option<(Literal, TypeId)>, SmeltError> {
        let pair = match expr {
            Expr::NumberLiteral(number) => match &number.value {
                Number::Int(int_value) => {
                    let value = int_value.as_i64().ok_or_else(|| {
                        SmeltError::unsupported(
                            self.span(number.range),
                            "class-variable integer literal is out of i64 range",
                        )
                    })?;
                    (Literal::Int(value), self.intern_type(Type::PyInt))
                }
                Number::Float(value) => {
                    (Literal::Float(*value), self.intern_type(Type::Float))
                }
                Number::Complex { .. } => return Ok(None),
            },
            Expr::StringLiteral(value) => (
                Literal::String(value.value.to_str().to_owned()),
                self.intern_type(Type::PyStr),
            ),
            Expr::BooleanLiteral(value) => {
                (Literal::Bool(value.value), self.intern_type(Type::Bool))
            }
            _ => return Ok(None),
        };
        Ok(Some(pair))
    }

    /// `func` without its `@abstractmethod` decorator, and with a stub body
    /// (only `...`, `pass` or a docstring) replaced by
    /// `raise NotImplementedError`; any other body is kept.
    fn abstract_method_with_body(&self, class: &StmtClassDef, func: &StmtFunctionDef) -> Result<StmtFunctionDef, SmeltError> {
        let scope = EvalScope::ClassBody { class_start: class.range.start(), at: func.range.start() };
        let owner = format!("method '{}'", func.name);
        let mut decorators = Vec::new();
        for decorator in &func.decorator_list {
            if self.denoted_stdlib_name(&decorator.expression, scope, &owner)? != Some(StdlibName::AbstractMethod) {
                decorators.push(decorator.clone());
            }
        }
        let stub = func.body.iter().all(|statement| match statement {
            Stmt::Pass(_) => true,
            Stmt::Expr(expr) => matches!(expr.value.as_ref(), Expr::EllipsisLiteral(_) | Expr::StringLiteral(_)),
            _ => false,
        });
        let mut lowered = func.clone();
        lowered.decorator_list = decorators.into();
        if stub {
            lowered.body = vec![self.synthesized_stmt("raise NotImplementedError", func.range)?].into();
        }
        Ok(lowered)
    }

    /// Lower an abstract Python method declaration to a HIR method signature.
    fn abstract_method_sig(&mut self, func: &StmtFunctionDef) -> Result<MethodSig, SmeltError> {
        let span = self.span(func.range);
        let mut params = Vec::new();
        for param in func.parameters.posonlyargs.iter().chain(&func.parameters.args).skip(1) {
            let annotation = param.parameter.annotation.as_deref().ok_or_else(|| {
                SmeltError::unsupported(
                    span,
                    format!(
                        "abstract method '{}': parameters require annotations",
                        func.name
                    ),
                )
            })?;
            params.push(ParamSig {
                name: self.intern_name(param.parameter.name.as_str()),
                ty: self.annotation_to_hir(annotation)?,
                span: self.span(param.parameter.range),
            });
        }
        let return_ty = func
            .returns
            .as_deref()
            .ok_or_else(|| {
                SmeltError::type_constraint(
                    span,
                    format!(
                        "abstract method '{}': return type annotation required",
                        func.name
                    ),
                )
            })
            .and_then(|annotation| self.annotation_to_hir(annotation))?;
        Ok(MethodSig {
            name: self.intern_name(func.name.as_str()),
            params,
            rest: None,
            required_params: None,
            return_ty,
            visibility: Visibility::Public,
            is_async: false,
            span,
        })
    }

    /// Lower a `typing.Protocol` class to a structural HIR interface.
    ///
    /// A protocol declares a structural type: any class whose members match
    /// conforms without naming it. That is exactly a TypeScript interface, so
    /// it lowers to the same item: an [`Item::Interface`] whose methods are
    /// method signatures and also function-typed fields (the vtable record
    /// codegen builds when a conforming class instance enters the interface
    /// type), and whose annotated attributes are fields. Call boundaries
    /// accept a conforming class through [`Self::structurally_conforms`].
    ///
    /// Members must be stubs: methods annotated and with a `...`, `pass` or
    /// docstring body, attributes annotated without a value. A default method
    /// body (inherited only by classes that subclass the protocol explicitly)
    /// and static/class methods or properties are rejected.
    fn protocol_def(
        &mut self,
        class: &StmtClassDef,
        class_name_str: &str,
        bases: ProtocolBases,
        hir_module: &mut Module,
    ) -> Result<(), SmeltError> {
        let ProtocolBases {
            type_params,
            parents,
        } = bases;
        let span = self.span(class.range);
        let name = self.intern_name(class_name_str);
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        for body_stmt in &class.body {
            match body_stmt {
                Stmt::FunctionDef(func) if is_property_accessor(func, false) || is_property_accessor(func, true) => {
                    self.protocol_property(func, (&mut fields, &mut methods))?;
                }
                Stmt::FunctionDef(func) => {
                    if func.decorator_list.iter().any(|decorator| !is_decorated_with(std::slice::from_ref(decorator), "abstractmethod")) {
                        return Err(SmeltError::unsupported(
                            self.span(func.range),
                            format!(
                                "protocol '{class_name_str}': decorated member '{}' is not supported",
                                func.name
                            ),
                        ));
                    }
                    if !is_stub_body(&func.body) {
                        return Err(SmeltError::unsupported(
                            self.span(func.range),
                            format!(
                                "protocol '{class_name_str}': method '{}' has a default implementation, which is not supported",
                                func.name
                            ),
                        ));
                    }
                    let mut sig = self.abstract_method_sig(func)?;
                    sig.is_async = func.is_async;
                    sig.required_params = Some(
                        func.parameters
                            .posonlyargs
                            .iter()
                            .chain(&func.parameters.args)
                            .skip(1)
                            .filter(|param| param.default.is_none())
                            .count(),
                    );
                    // A defaulted parameter is an optional, as the methods of
                    // the classes that conform declare it: a call that leaves
                    // it out passes `None`, and the method reads its default.
                    let defaulted = func.parameters.posonlyargs.iter().chain(&func.parameters.args).skip(1).map(|param| param.default.is_some()).collect::<Vec<_>>();
                    for (param, has_default) in sig.params.iter_mut().zip(defaulted) {
                        if has_default && !self.type_admits_none(param.ty) {
                            param.ty = self.intern_type(Type::Optional(param.ty, smelt_hir::Absence::Undefined));
                        }
                    }
                    let function_ty = self.intern_type(Type::Function(sig.function_type()));
                    fields.push(Field {
                        name: sig.name,
                        ty: function_ty,
                        visibility: Visibility::Public,
                        optional: false,
                        span: sig.span,
                    });
                    methods.push(sig);
                }
                Stmt::AnnAssign(ann) if ann.value.is_none() => {
                    let Expr::Name(target) = ann.target.as_ref() else {
                        return Err(SmeltError::unsupported(
                            self.span(ann.range),
                            "protocol attribute target must be a simple name",
                        ));
                    };
                    let ty = self.annotation_to_hir(&ann.annotation)?;
                    fields.push(Field {
                        name: self.intern_name(target.id.as_str()),
                        ty,
                        visibility: Visibility::Public,
                        optional: matches!(self.ctx.krate.types.get(ty), Some(Type::Optional(..))),
                        span: self.span(ann.range),
                    });
                }
                Stmt::Pass(_) => {}
                Stmt::Expr(expr)
                    if matches!(
                        expr.value.as_ref(),
                        Expr::StringLiteral(_) | Expr::EllipsisLiteral(_)
                    ) => {}
                other => {
                    return Err(SmeltError::unsupported(
                        self.span(other.range()),
                        format!(
                            "protocol '{class_name_str}': unsupported protocol body statement '{}'",
                            stmt_kind_name(other)
                        ),
                    ));
                }
            }
        }
        let item = self.ctx.krate.push_item(Item::Interface(smelt_hir::Interface {
            name,
            span,
            type_params,
            extends: parents,
            fields,
            methods,
            index: None,
            decode_facts: Vec::new(),
        }));
        self.items.insert(class_name_str.to_owned(), item);
        hir_module.items.push(item);
        Ok(())
    }

    /// Add the property that `function`, a getter or a setter in a protocol,
    /// declares to its `fields`, and the method it asks for to its `methods`.
    fn protocol_property(&mut self, function: &StmtFunctionDef, (fields, methods): (&mut Vec<Field>, &mut Vec<MethodSig>)) -> Result<(), SmeltError> {
        let span = self.span(function.range);
        if !is_stub_body(&function.body) {
            return Err(SmeltError::unsupported(span, format!("protocol property '{}' has a default implementation, which is not supported", function.name)));
        }
        let mut signature = self.abstract_method_sig(function)?;
        let accessors = crate::protocol_accessors::protocol_accessors(&mut self.ctx.krate, signature.name);
        if is_property_accessor(function, false) {
            fields.push(Field { name: signature.name, ty: signature.return_ty, visibility: Visibility::Public, optional: false, span });
            signature.name = accessors.read;
        } else {
            signature.name = accessors.store;
        }
        signature.required_params = Some(signature.params.len());
        methods.push(signature);
        Ok(())
    }

    /// Whether a value of type `supplied` conforms to the protocol type
    /// `expected` (see [`Self::protocol_def`]).
    ///
    /// Structural, as Python's static type checkers define it: `supplied` (a class,
    /// or another protocol) must have every method of the protocol and of the
    /// protocols it extends, each with the same parameter count, parameters
    /// that accept the protocol's (contravariant) and a return the protocol's
    /// accepts (covariant), plus every protocol attribute at its declared
    /// type. The value keeps its own type in HIR; codegen builds the
    /// interface's method record where it enters the protocol type, as it does
    /// for a TypeScript class passed where an interface is expected.
    fn structurally_conforms(&mut self, expected: TypeId, supplied: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        let (Some(&Type::Class { name: protocol, .. }), Some(&Type::Class { name: value, .. })) =
            (types.get(expected), types.get(supplied))
        else {
            return false;
        };
        let Some((methods, attributes)) = self.protocol_members(protocol) else {
            return false;
        };
        // A member that answers another of the same (`next(self) -> Linked`) asks
        // this again: the two conform unless something else says they do not.
        if self.conforming.contains(&(expected, supplied)) {
            return true;
        }
        self.conforming.push((expected, supplied));
        let conforms = self.members_conform((expected, supplied), value, &methods, attributes);
        self.conforming.pop();
        conforms
    }

    /// Whether the members of `supplied`, an instance of the class `value`, are what
    /// the protocol type `expected` asks for (see [`Self::structurally_conforms`]).
    fn members_conform(&mut self, (expected, supplied): (TypeId, TypeId), value: Symbol, methods: &[(Symbol, MethodSig)], attributes: Vec<(Symbol, Field)>) -> bool {
        let value_methods = self.member_signatures(value);
        let methods_conform = methods.iter().all(|(owner, wanted)| {
            value_methods.iter().any(|(value_owner, signature)| {
                signature.name == wanted.name
                    && signature.params.len() == wanted.params.len()
                    && signature.params.iter().zip(&wanted.params).all(|(param, wanted_param)| {
                        let accepted = self.member_type(supplied, *value_owner, *param);
                        let passed = self.member_type(expected, *owner, wanted_param.ty);
                        accepted == passed || self.type_assignable_to(passed, accepted) || self.is_value_of(passed, accepted)
                    })
                    && {
                        let returned = self.member_type(supplied, *value_owner, signature.return_ty);
                        let read = self.member_type(expected, *owner, wanted.return_ty);
                        returned == read || self.type_assignable_to(returned, read) || self.is_value_of(returned, read)
                    }
            })
        });
        // What a method answers is compared with the methods.
        let mut plain = attributes;
        plain.retain(|(_, field)| {
            let accessors = crate::protocol_accessors::protocol_accessors(&mut self.ctx.krate, field.name);
            !methods.iter().any(|(_, method)| method.name == accessors.read)
        });
        methods_conform
            && plain.iter().all(|(owner, field)| {
                let read = self.member_type(expected, *owner, field.ty);
                self.field_type(supplied, field.name).is_ok_and(|ty| ty == read)
            })
    }

    /// The methods and plain attributes a protocol interface requires,
    /// including those of the protocols it extends, each with the protocol
    /// that writes it; `None` when `name` is not an interface.
    fn protocol_members(&self, name: Symbol) -> Option<ProtocolMembers> {
        let interface = self.ctx.krate.items.iter().find_map(|item| match item {
            Item::Interface(interface) if interface.name == name => Some(interface),
            _ => None,
        })?;
        let mut methods = interface.methods.iter().map(|method| (name, method.clone())).collect::<Vec<_>>();
        let mut attributes = interface
            .fields
            .iter()
            .filter(|field| !methods.iter().any(|(_, method)| method.name == field.name))
            .map(|field| (name, field.clone()))
            .collect::<Vec<_>>();
        for parent in &interface.extends {
            if let Some((parent_methods, parent_fields)) = self.protocol_members(parent.parent) {
                methods.extend(parent_methods);
                attributes.extend(parent_fields);
            }
        }
        Some((methods, attributes))
    }

    /// Every instance method a class has (inherited ones included), or every
    /// method a protocol requires, with the class that writes it.
    fn member_signatures(&self, name: Symbol) -> Vec<(Symbol, MemberSignature)> {
        if let Some((methods, _)) = self.protocol_members(name) {
            return methods
                .into_iter()
                .map(|(owner, sig)| {
                    let params = sig.params.iter().map(|param| param.ty).collect();
                    (owner, MemberSignature { name: sig.name, params, return_ty: sig.return_ty })
                })
                .collect();
        }
        self.effective_hir_class_methods(name)
            .into_iter()
            .filter_map(|method| match self.item_ref(method) {
                Item::Function(function) => {
                    let owner = match function.owner {
                        FunctionOwner::ClassMethod { class, .. } => class,
                        _ => name,
                    };
                    let params = function.params.iter().skip(1).map(|param| param.ty).collect();
                    Some((owner, MemberSignature { name: function.name, params, return_ty: function.return_ty }))
                }
                _ => None,
            })
            .collect()
    }

    /// Reserve an [`ItemId`] for every ordinary/class/static method in `class`
    /// *before* any method body is lowered.
    ///
    /// Method resolution at call sites (`self.helper()`, `cls.helper()`,
    /// `Class.helper()`) looks methods up by name in [`Self::class_methods`] /
    /// [`Self::class_static_methods`]. Reserving placeholder items up front — keyed
    /// by each method's place in the class body so the main pass can overwrite the
    /// exact slot — makes intra-class forward references resolvable regardless of
    /// declaration order.
    ///
    /// The reservation set mirrors the main class-body loop exactly: it skips
    /// `__init__`/`__new__` (constructor-shaped), materialized
    /// descriptor callables (property getters/setters), and — under a
    /// materialized class — the `__init_subclass__`/`__set_name__` hooks. Each
    /// remaining instance method is registered in [`Self::class_methods`]; each
    /// `@staticmethod` / `@classmethod` is registered in
    /// [`Self::class_static_methods`] (both dispatch receiver-free).
    fn reserve_class_method_slots(
        &mut self,
        class: &StmtClassDef,
        class_name_str: &str,
        class_sym: Symbol,
        materialized_hooks_skipped: bool,
    ) -> Result<HashMap<usize, ItemId>, SmeltError> {
        let mut slots: HashMap<usize, ItemId> = HashMap::new();
        for (place, body_stmt) in class.body.iter().enumerate() {
            let Stmt::FunctionDef(source_func) = body_stmt else {
                continue;
            };
            if materialized_hooks_skipped
                && matches!(source_func.name.as_str(), "__init_subclass__" | "__set_name__")
            {
                continue;
            }
            if self.is_materialized_descriptor_callable(source_func) {
                continue;
            }
            // An `@abstractmethod` is reserved as the ordinary method the main
            // pass lowers it to (without the decorator).
            let stripped;
            let func = if self.is_abstractmethod(class, source_func)? {
                stripped = self.abstract_method_with_body(class, source_func)?;
                &stripped
            } else {
                source_func
            };
            let method_name = func.name.as_str();
            let is_static = Self::is_staticmethod(func);
            // `__init__`/`__new__` are constructor-shaped and are not exposed
            // through the method registries; leave them to the main pass.
            if !is_static && matches!(method_name, "__init__" | "__new__") {
                continue;
            }
            // A `@classmethod` dispatches receiver-free like a `@staticmethod`
            // (its implicit `cls` is erased to the concrete class), so it is
            // reserved as a static method and registered in `class_static_methods`.
            let is_classmethod = !is_static && self.is_classmethod(func)?;
            let receiver_free = is_static || is_classmethod;
            let method_sym = self.intern_name(method_name);
            let owner = if receiver_free {
                FunctionOwner::ClassStaticMethod {
                    class: class_sym,
                    method: method_sym,
                }
            } else {
                FunctionOwner::ClassMethod {
                    class: class_sym,
                    method: method_sym,
                }
            };
            // Record the real return type now: a sibling body lowered *before*
            // this method resolves the call through this placeholder, so its
            // return type must already be accurate. This mirrors the return-type
            // reconciliation the main pass performs. When it cannot be resolved
            // the main pass reports the missing-annotation error; a `None`
            // placeholder here is only a stand-in until then.
            let return_ty = self
                .resolve_return_ty(func, func.returns.as_deref(), ReturnOwner::Method)
                .unwrap_or_else(|| self.intern_type(Type::UNDEFINED));
            let placeholder = Item::Function(Function {
                name: method_sym,
                span: self.span(func.range),
                // Methods take generics from the owning class.
                type_params: Vec::new(),
                params: Vec::new(),
                rest: None,
                required_params: None,
                length: None,
                return_ty,
                is_async: false,
                is_test: false,
                body: None,
                owner,
            });
            let item_id = self.ctx.krate.push_item(placeholder);
            let registry = if receiver_free {
                &mut self.class_static_methods
            } else {
                &mut self.class_methods
            };
            registry
                .entry(class_name_str.to_owned())
                .or_default()
                .insert(method_name.to_owned(), item_id);
            slots.insert(place, item_id);
        }
        Ok(slots)
    }

    /// Clone the inherited effective methods under reserved super aliases.
    ///
    /// Rust has no inherent-method inheritance and Smelt stores base fields
    /// directly on the derived struct. Re-emitting the base body as a derived
    /// method is therefore the typed equivalent of Python's next-MRO dispatch:
    /// `super().f(x)` becomes `self.__smelt_super_f(x)` without an erased base
    /// object or dynamic method table.
    fn reserve_super_method_aliases(
        &mut self,
        class_name: &str,
        class_sym: Symbol,
    ) -> Result<Vec<ItemId>, SmeltError> {
        // What the class inherits: the effective methods of its MRO after
        // itself (under single inheritance, its base's effective methods).
        let mro = self.class_mro(class_sym);
        let methods = self.effective_methods_over(&mro[1..]);
        let mut aliases = Vec::with_capacity(methods.len());
        for method_id in methods {
            let Item::Function(base_method) = self.item_ref(method_id) else {
                continue;
            };
            let mut alias = base_method.clone();
            let Some(method_name) = self
                .ctx
                .krate
                .symbols
                .get(base_method.name)
                .map(ToOwned::to_owned)
            else {
                continue;
            };
            if method_name.starts_with("__smelt$super$") || method_name.starts_with(CLASS_LOOKUP) || method_name.starts_with(CLASS_CALL) || [TYPED_EQ, COVERS].contains(&method_name.as_str()) || method_name.starts_with(EQUALS) || ORDERS.iter().any(|order| order.chosen == method_name) {
                continue;
            }
            // `$` is not legal in a Python identifier, giving this synthetic
            // symbol a collision-free namespace. Rust sanitization renders it
            // as the readable `__smelt_super_<method>` inherent method.
            let alias_name = format!("__smelt$super${method_name}");
            let alias_sym = self.intern_synthesized_name(&alias_name);
            alias.name = alias_sym;
            alias.owner = FunctionOwner::ClassMethod {
                class: class_sym,
                method: alias_sym,
            };
            let alias_id = self.ctx.krate.push_item(Item::Function(alias));
            self.share_method_parameters(alias_id, method_id);
            self.inherit_call_shape(alias_id, method_id, 0);
            self.class_methods
                .entry(class_name.to_owned())
                .or_default()
                .insert(alias_name, alias_id);
            aliases.push(alias_id);
        }
        Ok(aliases)
    }

    /// Record, for every class in `stmts` (qualified by `outer`), the methods
    /// its bodies call as `super().name(...)` (`super().__init__` is a
    /// statement of its own, `super_init_statement`), and the getters they
    /// read as `super().name`.
    fn collect_super_called_methods(&mut self, stmts: &[Stmt], outer: Option<&str>) {
        /// Collects the method names of `super().name(...)` calls.
        struct SuperCalls(HashSet<String>);
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for SuperCalls {
            fn visit_expr(&mut self, expr: &'a Expr) {
                // `super().__init__` is collected too: where `__init__` is a
                // method it is an ordinary method call
                // (`reserve_super_call_aliases`).
                if let Expr::Call(call) = expr
                    && let Some(method) = ModuleBuilder::super_receiver_method(call)
                {
                    self.0.insert(method.to_owned());
                }
                // A property read through `super()` calls its getter.
                if let Expr::Attribute(attribute) = expr
                    && let Some(property) = ModuleBuilder::super_attribute(attribute)
                {
                    self.0.insert(ModuleBuilder::super_getter_name(property));
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
        }
        for stmt in stmts {
            let Stmt::ClassDef(class) = stmt else {
                continue;
            };
            let name = outer.map_or_else(|| class.name.to_string(), |enclosing| format!("{enclosing}.{}", class.name));
            let mut calls = SuperCalls(HashSet::new());
            for member in &class.body {
                if let Stmt::FunctionDef(func) = member {
                    ruff_python_ast::visitor::Visitor::visit_body(&mut calls, &func.body);
                }
            }
            if !calls.0.is_empty() {
                self.super_called_methods.insert(name.clone(), calls.0);
            }
            self.collect_super_called_methods(&class.body, Some(&name));
        }
    }

    /// The name of the alias through which a body of class `definer` calls
    /// `super().method(...)`: `__smelt$super$<definer>$<method>`.
    fn super_call_alias_name(definer: &str, method: &str) -> String {
        format!("__smelt$super${}${method}", definer.replace('.', "$"))
    }

    /// Give class `class_name` the definer aliases the `super()` calls of
    /// every body it runs need.
    ///
    /// `super().f()` in a method of class `D` calls the `f` the class after
    /// `D` in the instance's MRO defines. Smelt emits an inherited method's
    /// body on each class that inherits it (`self` is the inheriting class),
    /// so the call cannot name one fixed method: in
    /// `class B(A): def f(self): return super().f()` run on a `C(B)`
    /// instance, `self.<alias>` is resolved on `C`. Each body of `D` therefore
    /// calls `D`'s own alias, `__smelt$super$D$f`, and every class `C` whose
    /// MRO contains `D` (`D` itself included) defines that alias as the
    /// definition of `f` that follows `D` in `C`'s MRO (C3 order; under single
    /// inheritance, the nearest definition in `D`'s base chain). (A single
    /// alias per class, `__smelt$super$f`, resolved to `B.f` itself on `C`
    /// and recursed forever.)
    ///
    /// `super().__init__()` gets an alias only where `__init__` is a method;
    /// when no class after `D` defines it, the alias is `object.__init__()`, which does nothing.
    fn reserve_super_call_aliases(
        &mut self,
        class_name: &str,
        class_sym: Symbol,
        class_ty: TypeId,
        span: Span,
    ) -> Vec<ItemId> {
        let method_init = self.has_method_init(class_name);
        let mut aliases = Vec::new();
        for definer_sym in self.class_mro(class_sym) {
            let Some(definer) = self.ctx.krate.symbols.source(definer_sym).map(ToOwned::to_owned) else {
                continue;
            };
            let mut methods = self.super_called_methods.get(&definer).cloned().unwrap_or_default().into_iter().collect::<Vec<_>>();
            methods.sort();
            for method in methods {
                let is_init = method == "__init__";
                if is_init && !method_init {
                    continue;
                }
                let alias_name = Self::super_call_alias_name(&definer, &method);
                let alias_sym = self.intern_synthesized_name(&alias_name);
                let Some(target) = self.method_after_in_mro(class_sym, definer_sym, &method) else {
                    if is_init {
                        let alias_id = self.synthesize_object_init_alias(class_sym, class_ty, alias_sym, span);
                        self.class_methods.entry(class_name.to_owned()).or_default().insert(alias_name, alias_id);
                        aliases.push(alias_id);
                    }
                    continue;
                };
                let Item::Function(function) = self.item_ref(target) else {
                    continue;
                };
                let mut alias = function.clone();
                alias.name = alias_sym;
                alias.owner = match alias.owner {
                    FunctionOwner::ClassStaticMethod { .. } => FunctionOwner::ClassStaticMethod { class: class_sym, method: alias_sym },
                    _ => FunctionOwner::ClassMethod { class: class_sym, method: alias_sym },
                };
                let alias_id = self.ctx.krate.push_item(Item::Function(alias));
                self.share_method_parameters(alias_id, target);
                self.inherit_call_shape(alias_id, target, 0);
                self.class_methods.entry(class_name.to_owned()).or_default().insert(alias_name, alias_id);
                aliases.push(alias_id);
            }
        }
        aliases
    }

    /// Classify the typed Python `__add__` operator protocol for backend trait emission.
    ///
    /// `__add__`, `__str__` and `__repr__` (and their super aliases) are
    /// classified. Protocol metadata is
    /// explicit HIR rather than a backend name check, so a TypeScript method
    /// that happens to use the same spelling does not acquire Python operator
    /// semantics. An inherited `__add__` is represented by the derived class's
    /// typed super alias.
    fn python_class_protocols(
        &self,
        methods: &[ItemId],
    ) -> Result<Vec<ClassProtocol>, SmeltError> {
        let named_method = |wanted: &str| {
            methods.iter().copied().find(|method| {
                matches!(
                    self.item_ref(*method),
                    Item::Function(function)
                        if self.ctx.krate.symbols.get(function.name) == Some(wanted)
                )
            })
        };
        let mut protocols = Vec::new();
        // `__str__`/`__repr__` take only `self` and answer a `str`; the text a
        // class has is its own method's, or the one its base defines.
        for name in ["__str__", "__repr__"] {
            let Some(method) = named_method(name).or_else(|| named_method(&format!("__smelt$super${name}"))) else {
                continue;
            };
            let Item::Function(function) = self.item_ref(method) else {
                continue;
            };
            if function.params.len() != 1
                || function.is_async
                || !matches!(self.ctx.krate.types.get(function.return_ty), Some(Type::PyStr))
            {
                return Err(SmeltError::unsupported(
                    function.span,
                    format!("Python {name} must be synchronous, take only self and return str"),
                ));
            }
            protocols.push(if name == "__str__" {
                ClassProtocol::Str { method }
            } else {
                ClassProtocol::Repr { method }
            });
        }
        Ok(protocols)
    }

    /// Return a class's effective instance methods: for each name, the
    /// definition the class's MRO resolves.
    fn effective_hir_class_methods(&self, class_sym: Symbol) -> Vec<ItemId> {
        self.effective_methods_over(&self.class_mro(class_sym))
    }

    /// The effective instance methods of the classes `mro` (an MRO or a tail
    /// of one, nearest first): collected from its last class towards its
    /// first, a nearer definition replacing a further one in place, so the
    /// order is base-first exactly as under single inheritance.
    fn effective_methods_over(&self, mro: &[Symbol]) -> Vec<ItemId> {
        let mut methods: Vec<ItemId> = Vec::new();
        for class_sym in mro.iter().rev() {
            let Some(class) = self.class_item_named(*class_sym) else {
                continue;
            };
            for &method in &class.methods {
                let method_name = match self.item_ref(method) {
                    Item::Function(function) => function.name,
                    _ => continue,
                };
                if let Some(existing) = methods.iter_mut().find(|candidate| {
                    matches!(self.item_ref(**candidate), Item::Function(function) if function.name == method_name)
                }) {
                    *existing = method;
                } else {
                    methods.push(method);
                }
            }
        }
        methods
    }

    /// Lower a method or constructor inside a class body.
    ///
    /// Handles `self` parameter injection, param annotation enforcement, and
    /// body lowering.  Returns the [`ItemId`] of the generated `Function` item.
    fn class_method(
        &mut self,
        class_name_str: &str,
        class_sym: Symbol,
        class_ty: TypeId,
        func: &StmtFunctionDef,
    ) -> Result<ItemId, SmeltError> {
        self.class_method_with_receiver(class_name_str, class_sym, class_ty, func, false, None)
    }

    /// Lower a Python class method to a HIR function item.
    ///
    /// When `is_static` is set the method is a `@staticmethod`: it takes no
    /// implicit `self`/`cls` receiver and is owned by
    /// [`FunctionOwner::ClassStaticMethod`] so codegen emits a receiver-free
    /// associated function resolvable via `Class.method(..)`.
    #[expect(
        clippy::too_many_arguments,
        reason = "class method lowering threads class identity and the static-receiver flag through one shared body"
    )]
    fn class_method_with_receiver(
        &mut self,
        class_name_str: &str,
        class_sym: Symbol,
        class_ty: TypeId,
        func: &StmtFunctionDef,
        is_static: bool,
        slot: Option<ItemId>,
    ) -> Result<ItemId, SmeltError> {
        // A method's own type parameters are the ones its signature names and
        // its class does not declare. A static or class method has no instance
        // that says the class's, so each call solves those as its own.
        let class_params = self.function_type_params.clone();
        let mut own_params = self.function_type_param_names(func);
        if is_static || self.is_classmethod(func)? {
            let annotations = func.parameters.iter().filter_map(|param| param.annotation()).chain(func.returns.as_deref()).collect::<Vec<_>>();
            let named = class_params.iter().filter(|name| annotations.iter().any(|annotation| mentions_one_of(annotation, [name.as_str()])));
            let missing = named.filter(|name| !own_params.contains(name)).cloned().collect::<Vec<_>>();
            own_params.extend(missing);
        } else {
            own_params.retain(|name| !class_params.contains(name));
        }
        self.function_type_params.extend(own_params.iter().cloned());
        let class_bounds = self.enter_bounds(&own_params, func.type_params.as_deref(), self.param_bounds.clone());
        let lowered = self.class_method_in_scope(class_name_str, class_sym, class_ty, func, is_static, slot, &own_params);
        self.param_bounds = class_bounds;
        self.function_type_params = class_params;
        lowered
    }

    /// [`Self::class_method_with_receiver`] with the method's own type
    /// parameters, `own_params`, in scope.
    #[expect(clippy::too_many_arguments, reason = "the arguments of the method it completes, and its type parameters")]
    fn class_method_in_scope(
        &mut self,
        class_name_str: &str,
        class_sym: Symbol,
        class_ty: TypeId,
        func: &StmtFunctionDef,
        is_static: bool,
        slot: Option<ItemId>,
        own_params: &[String],
    ) -> Result<ItemId, SmeltError> {
        let span = self.span(func.range);
        let method_name_str = func.name.as_str();
        let method_sym = self.intern_name(method_name_str);
        // `__init__` can be an ordinary method
        // (`docs/design/python-multiple-inheritance.md` §4).
        let is_init = !is_static
            && method_name_str == "__init__"
            && !self.has_method_init(class_name_str);
        let is_new = !is_static && method_name_str == "__new__";
        let is_classmethod = !is_static && self.is_classmethod(func)?;

        let generator = self.generator_signature(func)?;
        let declared_return_ty = if let Some((generator_ty, _)) = generator {
            generator_ty
        } else if is_init {
            self.intern_type(Type::UNDEFINED)
        } else if is_new && func.returns.is_none() {
            class_ty
        } else {
            // Reconcile any declared annotation with `ty`'s inferred actual
            // return type; error only when neither is available.
            match self.resolve_return_ty(func, func.returns.as_deref(), ReturnOwner::Method) {
                Some(ty) => ty,
                None => {
                    return Err(SmeltError::type_constraint(
                        span,
                        format!(
                            "method '{class_name_str}.{method_name_str}' must have an explicit return type annotation"
                        ),
                    ));
                }
            }
        };

        // An `async def` method is a coroutine like an `async def` function:
        // its call answers an awaitable, and `await` is legal in its body.
        let return_ty = if func.is_async {
            self.future_type(declared_return_ty)
        } else {
            declared_return_ty
        };
        // A fresh function scope, restored on every exit (see `with_fn_scope`).
        let (fn_body, params, variadics, deferred) = self.with_fn_scope(FnKind::of(func.is_async), |this| {
            let mut fn_body = Body::new(None, span);
            this.scope.returned = Some(declared_return_ty);
            this.scope.qualname = Some(format!("{class_name_str}.{method_name_str}"));
            this.scope.generator = generator.map(|(_, scope)| scope);
            fn_body.set_generator(generator.is_some());
            let mut params: Vec<Param> = Vec::new();

            // Add the implicit receiver local for use inside the method body.
            // A `@staticmethod` has no implicit receiver, so this is skipped and all
            // declared parameters are lowered as ordinary function parameters.
            let implicit_receiver_name = if is_classmethod || is_new {
                "cls"
            } else {
                "self"
            };
            if !is_static {
                let self_sym = this.intern_name(implicit_receiver_name);
                let self_local = fn_body.push_local(LocalDecl {
                    name: Some(self_sym),
                    ty: class_ty,
                    mutable: false,
                    span,
                });
                this.scope.locals
                    .insert(implicit_receiver_name.to_owned(), self_local);
                if !is_init && !is_classmethod && !is_new {
                    fn_body.params.push(self_local);
                    params.push(Param {
                        name: self_sym,
                        local: self_local,
                        ty: class_ty,
                        span,
                    });
                }
            }

            let mut first = true;
            let mut pending_defaults = Vec::new();
            for param_with_default in func.parameters.iter_non_variadic_params() {
                let p = &param_with_default.parameter;
                let param_name_str = p.name.as_str();
                // Skip the implicit receiver; it was added above. Static methods
                // have no implicit receiver, so every parameter is a real argument.
                if !is_static
                    && first
                    && (param_name_str == implicit_receiver_name
                        || ((is_classmethod || is_new) && param_name_str == "self"))
                {
                    first = false;
                    continue;
                }
                first = false;

                let param_ty = match p.annotation.as_deref() {
                    Some(ann) => this.annotation_to_hir(ann)?,
                    None => this.unannotated_param_ty(p, param_with_default.default.as_deref()),
                };

                // A parameter with a default takes `None` when the caller
                // leaves it out; the prologue below puts the default in its
                // place, as for a function (`default_params.rs`).
                let defaulted = match param_with_default.default.as_deref() {
                    Some(default) => this.defaulted_param(param_name_str, param_ty, default, span)?,
                    None => None,
                };
                let local_ty = defaulted.as_ref().map_or(param_ty, |found| found.optional_ty);
                let param_sym = this.intern_name(param_name_str);
                let local = fn_body.push_local(LocalDecl {
                    name: Some(param_sym),
                    ty: local_ty,
                    mutable: false,
                    span: this.span(p.range),
                });
                fn_body.params.push(local);
                this.scope.locals.insert(param_name_str.to_owned(), local);
                params.push(Param {
                    name: param_sym,
                    local,
                    ty: local_ty,
                    span: this.span(p.range),
                });
                if let Some(found) = defaulted
                    && let Some(default_expr) = param_with_default.default.as_deref()
                {
                    pending_defaults.push((param_name_str, local, found, default_expr));
                }
            }
            for (pending_name, pending_local, pending_default, default_expr) in pending_defaults {
                this.default_prologue(pending_name, pending_local, &pending_default, default_expr, &mut fn_body)?;
            }
            let unlisted = usize::from(is_init || is_classmethod || is_new);
            let variadics = this.declare_packed(&func.parameters, unlisted, &mut params, &mut fn_body)?;
            if is_init {
                this.declare_class_value_params(class_sym, &mut params, &mut fn_body)?;
                let defaults = this.defaults_before(class_sym, func);
                this.store_instance_defaults(&defaults, &mut fn_body)?;
            }
            let param_names = func.parameters.iter().map(|param| param.name().as_str()).collect::<Vec<_>>();
            this.scope.single_binding = Self::single_binding_names(&param_names, &func.body);
            this.scope.named_values = Self::named_values(&param_names, &func.body);
            this.scope.own_names = Self::own_names(&param_names, &func.body);
            this.scope.puts = puts_of(&func.body);
            let deferred = this.lower_or_defer_statements(func, &mut fn_body)?;
            Ok((fn_body, params, variadics, deferred))
        })?;

        let body_id = self.ctx.krate.push_body(fn_body);
        if let Some(scope) = deferred {
            self.defer_body(func, body_id, scope, class_name_str);
        }

        // A `@classmethod` lowers to a receiver-free associated function, the
        // same owner a `@staticmethod` uses. Python binds its implicit `cls` to
        // the class object, not an instance, so codegen must emit
        // `Class::method(args)` (no `&self`). `cls(..)`/`cls.helper(..)` inside
        // the body are lowered to concrete class construction / associated calls
        // (see `cls_receiver_call_expression` and `class_method_dispatch`), so
        // the `cls` local is never dereferenced as a receiver.
        let owner = if is_init {
            FunctionOwner::Constructor { class: class_sym }
        } else if is_static || is_classmethod {
            FunctionOwner::ClassStaticMethod {
                class: class_sym,
                method: method_sym,
            }
        } else {
            FunctionOwner::ClassMethod {
                class: class_sym,
                method: method_sym,
            }
        };

        let item = Item::Function(Function {
            name: method_sym,
            span,
            // Methods take generics from the owning class.
            type_params: self.type_param_defs(own_params, span),
            params,
            rest: None,
            required_params: None,
            length: None,
            return_ty,
            is_async: func.is_async,
            is_test: false,
            body: Some(body_id),
            owner,
        });
        // Reuse the slot reserved by the pre-pass when present so any earlier
        // sibling body that resolved a forward reference to this method keeps a
        // valid `ItemId`; otherwise append a fresh item.
        let method = match slot {
            Some(item_id) => {
                let index = usize::try_from(item_id.0).unwrap_or(usize::MAX);
                self.ctx.krate.items[index] = item;
                item_id
            }
            None => self.ctx.krate.push_item(item),
        };
        self.record_method_parameters(method, class_name_str, func);
        let parameters = call_shape((self.module_name(), format!("{class_name_str}.{method_name_str}")), &func.parameters);
        self.record_call_shape(method, CallShape { parameters, variadics });
        Ok(method)
    }

    // Class helper lowering continues in `class_init.rs`.
}

/// Pair each field in a parallel assignment with its own initializer.
fn constructor_statements(initializer: &StmtFunctionDef) -> Vec<Stmt> {
    initializer.body.iter().flat_map(|statement| match statement {
        Stmt::Assign(assign) => match (assign.targets.as_slice(), assign.value.as_ref()) {
            ([Expr::Tuple(targets)], Expr::Tuple(values)) if targets.elts.len() == values.elts.len() => targets
                .elts
                .iter()
                .zip(&values.elts)
                .map(|(target, value)| {
                    let mut single = assign.clone();
                    single.targets = vec![target.clone()];
                    single.value = Box::new(value.clone());
                    Stmt::Assign(single)
                })
                .collect::<Vec<_>>(),
            _ => vec![statement.clone()],
        },
        _ => vec![statement.clone()],
    }).collect()
}
