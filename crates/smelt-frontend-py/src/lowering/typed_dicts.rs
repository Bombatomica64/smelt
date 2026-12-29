// `typing.TypedDict` classes, written as the classes their dictionaries are.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     class Row(TypedDict):            class Row:
//         id: int                          id: int
//         name: NotRequired[str]           name: str | None
//                                          smelt_order: list[str] | None
//                                          def get_name(self) -> str: ...
//
// A `TypedDict` says which keys a dictionary has and what each holds, so its
// dictionaries are a struct with one typed field per key, which is what a hand
// port writes. Two things a struct does not say, and a dictionary does:
//
// - whether it has a key that may be missing: the field is optional, and beside
//   one whose value may itself be `None` a `bool` tells the two apart;
// - the order its keys were added in, which its text and a loop over it follow:
//   `smelt_order` holds it where it is not the one the class declares.
//
// A program with values of no static type can put a key in one that the class
// does not declare (`json.loads`). `smelt_rest` holds those; no other program
// has it.
//
// Only the classes are written here, before anything is lowered, with the
// methods the program's uses ask for. `typed_dict_uses.rs` lowers the uses.

/// One key of a `TypedDict`.
#[derive(Debug, Clone)]
struct TypedDictEntry {
    /// The key.
    key: String,
    /// The field that holds its value.
    field: String,
    /// Whether every dictionary of the class has it.
    is_required: bool,
    /// The `bool` field that says whether the dictionary has the key, where
    /// `None` is also a value.
    flag: Option<String>,
    /// The type of its value.
    annotation: Expr,
    /// The only values that type has, where it lists them.
    literals: Option<Vec<Expr>>,
    /// The class that declares it.
    owner: String,
}

/// A `TypedDict` class of the program.
#[derive(Debug, Clone, Default)]
struct TypedDictClass {
    /// Its keys, its bases' first.
    entries: Vec<TypedDictEntry>,
    /// The names of the `TypedDict`s it is made of.
    bases: Vec<String>,
    /// Its type parameters.
    params: Vec<String>,
}

impl TypedDictClass {
    /// The entry of `key`.
    fn entry(&self, key: &str) -> Option<&TypedDictEntry> {
        self.entries.iter().find(|entry| entry.key == key)
    }
}

/// What the program does with its dictionaries, by the key as it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum KeyUse {
    /// `d["k"]`
    Read,
    /// `d["k"] = v`
    Store,
    /// `del d["k"]`
    Delete,
}

/// The `TypedDict`s of a program and what it asks of them.
#[derive(Debug, Clone, Default)]
struct TypedDicts {
    /// Each class, by its qualified name.
    classes: std::collections::BTreeMap<String, TypedDictClass>,
    /// The keys written as literals, with the use.
    uses: HashSet<(KeyUse, String)>,
    /// The uses with a key only running tells.
    computed: HashSet<KeyUse>,
    /// Whether a value of no static type may be one of these dictionaries.
    has_dynamic: bool,
    /// Whether one may be used as a plain dictionary.
    has_plain: bool,
    /// The classes of the program: no value of one is `None`.
    declared: HashSet<String>,
    /// The names of the types that list their values, each with the type.
    literal_names: HashMap<String, Expr>,
}

/// The names of a class made for a `TypedDict` that no field may take.
const TYPED_DICT_MEMBERS: [&str; 10] = ["self", "smelt_order", "smelt_rest", "ordered_keys", "add_key", "as_dict", "take_entries", "joined_keys", "key_at", "item_at"];

/// How a method of one key, or of a class, starts.
const TYPED_DICT_PREFIXES: [&str; 8] = ["get_", "set_", "remove_", "has_", "item_of_", "set_item_of_", "remove_item_of_", "copy_of_"];

/// The builtin types and generic ones no value of which is `None`.
const NEVER_NONE: [&str; 27] = [
    "int", "str", "float", "bool", "bytes", "bytearray", "complex", "list", "dict", "set", "frozenset", "tuple", "List", "Dict", "Set", "FrozenSet", "Tuple", "Sequence", "Mapping",
    "MutableMapping", "MutableSequence", "Iterable", "Iterator", "Callable", "Collection", "LiteralString", "Path",
];

/// The last name of `typing.X` or `X`, with what subscripts it.
fn typing_name(expr: &Expr) -> Option<(&str, Option<&Expr>)> {
    match expr {
        Expr::Subscript(subscript) => typing_name(&subscript.value).map(|(name, _)| (name, Some(subscript.slice.as_ref()))),
        Expr::Name(name) => Some((name.id.as_str(), None)),
        Expr::Attribute(attribute) => Some((attribute.attr.as_str(), None)),
        _ => None,
    }
}

/// `annotation` without `Required[..]`, `NotRequired[..]` and `ReadOnly[..]`, and
/// whether one of the first two says that the key has to be there.
fn key_qualifiers(annotation: &Expr) -> (&Expr, Option<bool>) {
    let (name, inner) = match typing_name(annotation) {
        Some((name @ ("Required" | "NotRequired" | "ReadOnly"), Some(inner))) => (name, inner),
        // `Annotated[NotRequired[int], ...]`
        Some(("Annotated", Some(Expr::Tuple(parts)))) => match parts.elts.first().map(key_qualifiers) {
            Some((inner, told @ Some(_))) => return (inner, told),
            _ => return (annotation, None),
        },
        _ => return (annotation, None),
    };
    let (value, told) = key_qualifiers(inner);
    let own = match name {
        "Required" => Some(true),
        "NotRequired" => Some(false),
        _ => None,
    };
    (value, own.or(told))
}

/// The value a keyword of the class statement or the call `TypedDict(..)` gives
/// `total`.
fn declared_total(keywords: &[ruff_python_ast::Keyword]) -> bool {
    !keywords.iter().any(|keyword| keyword.arg.as_deref() == Some("total") && matches!(&keyword.value, Expr::BooleanLiteral(flag) if !flag.value))
}

/// Reads what a program does with dictionaries.
struct TypedDictReader<'t> {
    /// What it found.
    found: &'t mut TypedDicts,
}

impl TypedDictReader<'_> {
    /// Note the use `kind` with the key `key`.
    fn note(&mut self, kind: KeyUse, key: &Expr) {
        if let Expr::StringLiteral(text) = key {
            self.found.uses.insert((kind, text.value.to_str().to_owned()));
        } else if !matches!(key, Expr::Slice(_) | Expr::NumberLiteral(_)) {
            self.found.computed.insert(kind);
        }
    }

    /// Note the uses of the method `method` called with `arguments`.
    fn note_method(&mut self, method: &str, arguments: &ruff_python_ast::Arguments) {
        let kinds: &[KeyUse] = match method {
            "get" => &[KeyUse::Read],
            "pop" => &[KeyUse::Read, KeyUse::Delete],
            "setdefault" => &[KeyUse::Read, KeyUse::Store],
            _ => &[],
        };
        for (kind, key) in kinds.iter().filter_map(|kind| arguments.args.first().map(|key| (*kind, key))) {
            self.note(kind, key);
        }
        if method == "update" {
            self.found.computed.insert(KeyUse::Store);
            self.note_entries(arguments);
        }
        self.found.has_plain |= matches!(method, "items" | "keys" | "values" | "update" | "copy" | "fromkeys" | "dumps" | "dump");
    }

    /// Note that each key `update(..)` is given is stored.
    fn note_entries(&mut self, arguments: &ruff_python_ast::Arguments) {
        for keyword in &arguments.keywords {
            self.found.uses.extend(keyword.arg.as_ref().map(|name| (KeyUse::Store, name.to_string())));
        }
        for given in &arguments.args {
            if let Expr::Dict(display) = given {
                display.items.iter().filter_map(|item| item.key.as_ref()).for_each(|key| self.note(KeyUse::Store, key));
            } else {
                self.found.computed.insert(KeyUse::Read);
            }
        }
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for TypedDictReader<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Import(import) => self.found.has_dynamic |= import.names.iter().any(|alias| alias.name.as_str() == "json"),
            Stmt::ImportFrom(import) => self.found.has_dynamic |= import.module.as_deref() == Some("json"),
            // The item is read, and stored again.
            Stmt::AugAssign(aug) => {
                if let Expr::Subscript(subscript) = aug.target.as_ref() {
                    self.note(KeyUse::Read, &subscript.slice);
                }
                self.found.has_plain |= aug.op == Operator::BitOr;
            }
            _ => {}
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Subscript(subscript) => self.note(
                match subscript.ctx {
                    ruff_python_ast::ExprContext::Store => KeyUse::Store,
                    ruff_python_ast::ExprContext::Del => KeyUse::Delete,
                    ruff_python_ast::ExprContext::Load | ruff_python_ast::ExprContext::Invalid => KeyUse::Read,
                },
                &subscript.slice,
            ),
            Expr::Call(call) => {
                let is_copied = call.arguments.args.iter().any(|given| !given.is_dict_expr()) && self.found.base_named(&call.func).is_some();
                self.found.has_plain |= is_copied || call.arguments.keywords.iter().any(|keyword| keyword.arg.is_none());
                // What only running tells is a `dict` can be changed as one.
                self.found.has_dynamic |= matches!((call.func.as_ref(), call.arguments.args.as_ref()), (Expr::Name(name), [_, class]) if name.id.as_str() == "isinstance" && ruff_python_ast::helpers::any_over_expr(class, |part| matches!(part, Expr::Name(tested) if matches!(tested.id.as_str(), "dict" | "Mapping" | "MutableMapping"))));
                if let Expr::Attribute(method) = call.func.as_ref() {
                    self.note_method(method.attr.as_str(), &call.arguments);
                }
            }
            Expr::Name(name) => {
                self.found.has_dynamic |= matches!(name.id.as_str(), "Any" | "object");
                self.found.has_plain |= matches!(name.id.as_str(), "dict" | "Mapping" | "MutableMapping" | "copy" | "deepcopy");
            }
            Expr::Attribute(attribute) => self.found.has_dynamic |= attribute.attr.as_str() == "Any",
            Expr::Dict(display) => self.found.has_plain |= display.items.iter().any(|item| item.key.is_none()),
            Expr::BinOp(operation) => self.found.has_plain |= operation.op == Operator::BitOr,
            Expr::Compare(compare) => self.found.has_plain |= compare.ops.iter().any(|op| matches!(op, CmpOp::Eq | CmpOp::NotEq | CmpOp::In | CmpOp::NotIn)),
            _ => {}
        }
        ruff_python_ast::visitor::walk_expr(self, expr);
    }

    // A type subscripts no dictionary. One in quotes says no less.
    fn visit_annotation(&mut self, annotation: &'a Expr) {
        let mut unquoted = annotation.clone();
        ruff_python_ast::visitor::transformer::Transformer::visit_annotation(&QuotedAnnotations, &mut unquoted);
        let mut names = HashSet::new();
        // The places of a `dict`, and of one that has its arguments.
        let (mut dicts, mut subscripted) = (Vec::new(), HashSet::new());
        ruff_python_ast::helpers::any_over_expr(&unquoted, |part| {
            match part {
                Expr::Subscript(subscript) => drop(subscripted.insert(subscript.value.range())),
                Expr::Name(name) if matches!(name.id.as_str(), "dict" | "Dict") => dicts.push(name.range()),
                _ => {}
            }
            names.extend(match part {
                Expr::Name(name) => Some(name.id.to_string()),
                Expr::Attribute(attribute) => Some(attribute.attr.to_string()),
                _ => None,
            });
            false
        });
        // A `dict` without arguments holds values of no static type, and a
        // `Mapping` that can be one of these dictionaries does.
        self.found.has_dynamic |= ["Any", "object", "Mapping", "MutableMapping"].iter().any(|name| names.contains(*name)) || dicts.iter().any(|dict| !subscripted.contains(dict));
        self.found.has_plain |= ["dict", "Dict", "Mapping", "MutableMapping"].iter().any(|name| names.contains(*name));
    }

    // `ty` may find no type for a parameter without one.
    fn visit_parameters(&mut self, parameters: &'a ruff_python_ast::Parameters) {
        self.found.has_dynamic |= parameters.iter().any(|parameter| parameter.annotation().is_none() && !matches!(parameter.name().as_str(), "self" | "cls"));
        ruff_python_ast::visitor::walk_parameters(self, parameters);
    }
}

/// Finds the displays that [`TypedDicts::read_displays`] notes.
struct DisplayReader<'t> {
    /// The `TypedDict`s of the program.
    known: &'t TypedDicts,
    /// The types of the module.
    types: &'t crate::ty_resolve::ResolvedTypes,
    /// Whether one was found.
    is_read: bool,
}

impl DisplayReader<'_> {
    /// The class a type is spelled as, without its arguments.
    fn class_of(&self, spelling: &str) -> Option<&TypedDictClass> {
        self.known.classes.get(spelling.split_once('[').map_or(spelling, |(name, _)| name))
    }

    /// Whether `given`, spread in a dictionary of `class`, may have a key that `class`
    /// does not declare. One of no known type may.
    fn has_other_keys(&self, class: &TypedDictClass, given: &Expr) -> bool {
        let spread = self.types.display_item_type_at(given.start()).and_then(|spelling| self.class_of(spelling));
        spread.is_none_or(|known| known.entries.iter().any(|entry| class.entry(&entry.key).is_none()))
    }

    /// Whether an item of `display`, of type `class`, has a key only running tells.
    fn is_read_from(&self, class: &TypedDictClass, display: &ruff_python_ast::ExprDict) -> bool {
        display.items.iter().any(|item| match &item.key {
            Some(key) => literal_key(key).is_none_or(|text| class.entry(text).is_none()),
            None => self.has_other_keys(class, &item.value),
        })
    }
}

impl<'a> ruff_python_ast::visitor::Visitor<'a> for DisplayReader<'_> {
    fn visit_expr(&mut self, expr: &'a Expr) {
        self.is_read |= match expr {
            Expr::Dict(display) => self.types.dict_display_type_at(display.start()).and_then(|spelling| self.class_of(spelling)).is_some_and(|class| self.is_read_from(class, display)),
            Expr::Call(call) => self.known.base_named(&call.func).and_then(|name| self.known.classes.get(name)).is_some_and(|class| {
                let spreads = call.arguments.keywords.iter().filter(|keyword| keyword.arg.is_none()).map(|keyword| &keyword.value);
                let given = |argument: &Expr| if let Expr::Dict(display) = argument { self.is_read_from(class, display) } else { self.has_other_keys(class, argument) };
                call.arguments.args.iter().chain(spreads).any(given)
            }),
            _ => false,
        };
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

/// The names a module gives `typing.TypedDict` and the modules that have it.
fn typed_dict_names(module: &ModModule) -> HashSet<String> {
    let mut names = HashSet::new();
    for stmt in &module.body {
        match stmt {
            Stmt::ImportFrom(import) if matches!(import.module.as_deref(), Some("typing" | "typing_extensions")) => {
                let taken = import.names.iter().filter(|alias| alias.name.as_str() == "TypedDict");
                names.extend(taken.map(|alias| alias.asname.as_ref().unwrap_or(&alias.name).to_string()));
            }
            Stmt::Import(import) => {
                let taken = import.names.iter().filter(|alias| matches!(alias.name.as_str(), "typing" | "typing_extensions"));
                names.extend(taken.map(|alias| format!("{}.TypedDict", alias.asname.as_ref().unwrap_or(&alias.name))));
            }
            _ => {}
        }
    }
    names
}

/// `module` with each `Row = TypedDict("Row", {..})` written as a class
/// statement. `None` when it has none.
fn with_functional_typed_dicts_written(module: &ModModule, names: &HashSet<String>) -> Option<ModModule> {
    let mut written = module.clone();
    let mut is_changed = false;
    for stmt in &mut written.body {
        if let Some(class) = functional_typed_dict(stmt, names) {
            *stmt = Stmt::ClassDef(class);
            is_changed = true;
        }
    }
    is_changed.then_some(written)
}

/// The class `Row = TypedDict("Row", {"id": int}, total=False)` declares. A key is
/// kept as the text of a string where a class body would name a variable.
fn functional_typed_dict(stmt: &Stmt, names: &HashSet<String>) -> Option<StmtClassDef> {
    let Stmt::Assign(assign) = stmt else {
        return None;
    };
    let ([Expr::Name(target)], Expr::Call(call)) = (assign.targets.as_slice(), assign.value.as_ref()) else {
        return None;
    };
    if !dotted_name(&call.func).is_some_and(|name| names.contains(&name)) {
        return None;
    }
    let Some(Expr::Dict(display)) = call.arguments.args.get(1) else {
        return None;
    };
    let parsed = ruff_python_parser::parse_module(&format!("class {}:\n    pass\n", target.id)).ok()?.into_syntax();
    let mut declared = parsed.body.into_iter().next()?;
    ModuleBuilder::relocate_synthesized(&mut declared, assign.range);
    let Stmt::ClassDef(mut class) = declared else {
        return None;
    };
    class.range = assign.range;
    let mut arguments = call.arguments.clone();
    arguments.args = vec![Expr::clone(&call.func)].into();
    class.arguments = Some(Box::new(arguments));
    class.body.clear();
    for item in &display.items {
        let declaration = StmtAnnAssign {
            node_index: ruff_python_ast::AtomicNodeIndex::default(),
            range: item.value.range(),
            target: Box::new(item.key.clone()?),
            annotation: Box::new(item.value.clone()),
            value: None,
            simple: false,
        };
        class.body.push(Stmt::AnnAssign(declaration));
    }
    Some(class)
}

/// The key a statement of the class body declares, with its annotation.
fn declared_key(stmt: &Stmt) -> Option<(String, &Expr)> {
    let Stmt::AnnAssign(declaration) = stmt else {
        return None;
    };
    match declaration.target.as_ref() {
        Expr::Name(name) => Some((name.id.to_string(), &declaration.annotation)),
        Expr::StringLiteral(text) => Some((text.value.to_str().to_owned(), &declaration.annotation)),
        _ => None,
    }
}

/// A name for the field of `key` that no member of the class and no field in
/// `taken` has.
fn typed_dict_field(key: &str, taken: &[TypedDictEntry]) -> String {
    let spelled = key.chars().map(|part| if part.is_ascii_alphanumeric() || part == '_' { part } else { '_' }).collect::<String>();
    let is_name = ruff_python_parser::parse_expression(&spelled).is_ok_and(|parsed| matches!(parsed.syntax().body.as_ref(), Expr::Name(_)));
    let is_member = |name: &str| TYPED_DICT_MEMBERS.contains(&name) || TYPED_DICT_PREFIXES.iter().any(|prefix| name.starts_with(prefix));
    let mut field = if spelled.starts_with("__") || spelled.starts_with(|first: char| first.is_ascii_digit()) || spelled.is_empty() {
        format!("key_{}", spelled.trim_start_matches('_'))
    } else if !is_name {
        format!("{spelled}_")
    } else if is_member(&spelled) {
        format!("key_{spelled}")
    } else {
        spelled
    };
    while taken.iter().any(|entry| entry.field == field) {
        field.push('_');
    }
    field
}

/// The types that `base`, a class with what subscripts it, is given.
fn type_arguments(base: &Expr) -> &[Expr] {
    match base {
        Expr::Subscript(subscript) => match subscript.slice.as_ref() {
            Expr::Tuple(several) => &several.elts,
            only => std::slice::from_ref(only),
        },
        _ => &[],
    }
}

/// The names of the type parameters of `class`.
fn class_type_params(class: &StmtClassDef) -> Vec<String> {
    let own = class.type_params.iter().flat_map(|params| params.iter()).map(|param| param.name().to_string());
    let generic = class.bases().iter().filter(|base| matches!(typing_name(base), Some(("Generic", _)))).flat_map(type_arguments);
    own.chain(generic.filter_map(dotted_name)).collect()
}

/// The name that `stmt` gives a `Literal[..]`, with it.
fn literal_type_name(stmt: &Stmt) -> Option<(String, Expr)> {
    let (target, value) = match stmt {
        Stmt::Assign(assign) => (assign.targets.first()?, assign.value.as_ref()),
        Stmt::AnnAssign(assign) => (assign.target.as_ref(), assign.value.as_deref()?),
        Stmt::TypeAlias(alias) => (alias.name.as_ref(), alias.value.as_ref()),
        _ => return None,
    };
    let Expr::Name(name) = target else {
        return None;
    };
    matches!(typing_name(value), Some(("Literal", Some(_)))).then(|| (name.id.to_string(), value.clone()))
}

impl TypedDicts {
    /// Read the modules of a program, each parsed.
    fn read<'module>(program: impl Iterator<Item = &'module ModModule>) -> Self {
        let mut found = Self::default();
        let modules = program.collect::<Vec<_>>();
        let named = modules.iter().map(|module| typed_dict_names(module)).collect::<Vec<_>>();
        if named.iter().all(HashSet::is_empty) {
            return found;
        }
        found.declared = modules.iter().flat_map(|module| classes_by_path(&module.body, "")).map(|(name, _)| name).collect();
        found.literal_names = modules.iter().flat_map(|module| &module.body).filter_map(literal_type_name).collect();
        for (module, names) in modules.iter().zip(&named) {
            let functional = with_functional_typed_dicts_written(module, names);
            for (name, class) in classes_by_path(&functional.as_ref().unwrap_or(module).body, "") {
                if class.bases().iter().any(|base| dotted_name(ruff_python_ast::helpers::map_subscript(base)).is_some_and(|base_name| names.contains(&base_name))) {
                    found.add(name, class);
                }
            }
        }
        found.add_derived(&modules);
        for module in modules {
            ruff_python_ast::visitor::Visitor::visit_body(&mut TypedDictReader { found: &mut found }, &module.body);
        }
        found
    }

    /// Note whether a display of `module`, whose types are `types`, makes a dictionary
    /// with keys that only running tells: such a one is read from a plain dictionary.
    fn read_displays(&mut self, module: &ModModule, types: &crate::ty_resolve::ResolvedTypes) {
        if self.has_dynamic || self.classes.is_empty() {
            return;
        }
        let mut reader = DisplayReader { known: self, types, is_read: false };
        ruff_python_ast::visitor::Visitor::visit_body(&mut reader, &module.body);
        self.has_dynamic = reader.is_read;
    }

    /// Add the classes made of those known, until there is no other.
    fn add_derived(&mut self, modules: &[&ModModule]) {
        loop {
            let before = self.classes.len();
            for module in modules {
                for (name, class) in classes_by_path(&module.body, "") {
                    if !self.classes.contains_key(&name) && class.bases().iter().any(|base| self.base_named(base).is_some()) {
                        self.add(name, class);
                    }
                }
            }
            if self.classes.len() == before {
                return;
            }
        }
    }

    /// The known class the base expression `base` names.
    fn base_named(&self, base: &Expr) -> Option<&str> {
        let name = dotted_name(ruff_python_ast::helpers::map_subscript(base))?;
        let last = name.rsplit('.').next()?;
        self.classes.get_key_value(&name).or_else(|| self.classes.get_key_value(last)).map(|(known, _)| known.as_str())
    }

    /// Add the class statement `class`, of the qualified name `name`.
    fn add(&mut self, name: String, class: &StmtClassDef) {
        use ruff_python_ast::visitor::transformer::Transformer as _;
        let bases = class.bases().iter().filter_map(|base| self.base_named(base)).map(str::to_owned).collect::<Vec<_>>();
        let mut entries: Vec<TypedDictEntry> = Vec::new();
        for (base, known) in class.bases().iter().filter_map(|base| Some((base, self.classes.get(self.base_named(base)?)?))) {
            // `Page[int]` has the entries of `Page[T]` with an `int` for `T`.
            let given = type_arguments(base);
            let parts = known.params.iter().map(String::as_str).zip(given).collect::<Vec<_>>();
            for inherited in &known.entries {
                if !entries.iter().any(|entry| entry.key == inherited.key) {
                    let mut entry = inherited.clone();
                    NamedParts { parts: &parts }.visit_expr(&mut entry.annotation);
                    entries.push(entry);
                }
            }
        }
        let is_total = declared_total(class.keywords());
        for (key, annotation) in class.body.iter().filter_map(declared_key) {
            let mut unquoted = annotation.clone();
            QuotedAnnotations.visit_annotation(&mut unquoted);
            let (value, told) = key_qualifiers(&unquoted);
            let is_required = told.unwrap_or(is_total);
            // A class may say more of a key than its base does.
            if let Some(known) = entries.iter_mut().find(|entry| entry.key == key) {
                known.annotation = value.clone();
                known.literals = self.listed_literals(value);
                known.owner.clone_from(&name);
                continue;
            }
            let field = typed_dict_field(&key, &entries);
            let flag = (!is_required && self.may_be_none(value)).then(|| format!("has_{field}"));
            entries.push(TypedDictEntry { key, field, is_required, flag, annotation: value.clone(), literals: self.listed_literals(value), owner: name.clone() });
        }
        self.classes.insert(name, TypedDictClass { entries, bases, params: class_type_params(class) });
    }

    /// The values that the type `annotation` names lists: `None` where it does not say
    /// which ones it has.
    fn listed_literals(&self, annotation: &Expr) -> Option<Vec<Expr>> {
        match (annotation, typing_name(annotation)) {
            (Expr::BinOp(union), _) => {
                let mut listed = self.listed_literals(&union.left)?;
                listed.extend(self.listed_literals(&union.right)?);
                Some(listed)
            }
            (_, Some(("Literal", Some(Expr::Tuple(values))))) => Some(values.elts.clone()),
            (_, Some(("Literal", Some(value)))) => Some(vec![value.clone()]),
            (_, Some((name, None))) => self.literal_names.get(name).and_then(|aliased| self.listed_literals(aliased)),
            _ => None,
        }
    }

    /// Whether a value of the type `annotation` names may be `None`: it does not
    /// say that it is none.
    fn may_be_none(&self, annotation: &Expr) -> bool {
        match annotation {
            Expr::BinOp(union) => self.may_be_none(&union.left) || self.may_be_none(&union.right),
            Expr::StringLiteral(_) => true,
            _ => match typing_name(annotation) {
                Some(("Literal", Some(values))) => ruff_python_ast::helpers::any_over_expr(values, |value| matches!(value, Expr::NoneLiteral(_))),
                Some(("Union", Some(Expr::Tuple(members)))) => members.elts.iter().any(|member| self.may_be_none(member)),
                Some(("Annotated", Some(Expr::Tuple(parts)))) => parts.elts.first().is_none_or(|part| self.may_be_none(part)),
                Some((name, _)) => !NEVER_NONE.contains(&name) && !self.declared.contains(name),
                None => true,
            },
        }
    }

    /// Whether the program writes the use `kind` of `key`.
    fn is_used(&self, kind: KeyUse, key: &str) -> bool {
        self.computed.contains(&kind) || self.uses.contains(&(kind, key.to_owned()))
    }

    /// `module` with its `TypedDict`s written as the classes they are. `None` in a
    /// program without any.
    fn written(&self, module: &ModModule) -> Option<ModModule> {
        if self.classes.is_empty() {
            return None;
        }
        let functional = with_functional_typed_dicts_written(module, &typed_dict_names(module));
        let mut written = functional.unwrap_or_else(|| module.clone());
        let own = classes_by_path(&written.body, "").into_iter().map(|(name, _)| name).collect::<HashSet<_>>();
        self.write_classes(&mut written.body, "", &own);
        Some(written)
    }

    /// Write the classes of `body`, inside the class `outer` of the module that
    /// declares the classes `own`.
    fn write_classes(&self, body: &mut [Stmt], outer: &str, own: &HashSet<String>) {
        for class in body.iter_mut().filter_map(|stmt| if let Stmt::ClassDef(class) = stmt { Some(class) } else { None }) {
            let name = if outer.is_empty() { class.name.to_string() } else { format!("{outer}.{}", class.name) };
            if let Some(known) = self.classes.get(&name) {
                TypedDictWriter { program: self, class: known, name: &name, own }.write(class);
            } else {
                self.write_classes(&mut class.body, &name, own);
            }
        }
    }
}

/// The name that stands for the type of the entry at `position` in the text of a
/// class.
fn entry_type(position: usize) -> String {
    format!("__smelt_item_{position}")
}

/// The alias for the type of the key of field `field` that the class `owner`, of
/// another module, declares.
fn foreign_entry_type(owner: &str, field: &str) -> String {
    format!("__smelt_item_of_{}_{field}", owner.replace('.', "_"))
}

/// Puts the types of the entries in the text of a class.
struct EntryTypes<'e> {
    /// The type of each entry.
    types: &'e [Expr],
}

impl ruff_python_ast::visitor::transformer::Transformer for EntryTypes<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        let named = match expr {
            Expr::Name(name) => name.id.strip_prefix("__smelt_item_").and_then(|position| position.parse::<usize>().ok()).and_then(|position| self.types.get(position)),
            _ => None,
        };
        match named {
            Some(ty) => *expr = ty.clone(),
            None => ruff_python_ast::visitor::transformer::walk_expr(self, expr),
        }
    }
}

/// Writes one `TypedDict` as a class.
struct TypedDictWriter<'t> {
    /// The program's.
    program: &'t TypedDicts,
    /// The class.
    class: &'t TypedDictClass,
    /// Its qualified name.
    name: &'t str,
    /// The classes of its module.
    own: &'t HashSet<String>,
}

impl TypedDictWriter<'_> {
    /// Replace the body of `class`.
    fn write(&self, class: &mut StmtClassDef) {
        let Ok(parsed) = ruff_python_parser::parse_module(&self.source()) else {
            return;
        };
        let Some(Stmt::ClassDef(made)) = parsed.into_syntax().body.into_iter().next() else {
            return;
        };
        let types = self.class.entries.iter().map(|entry| self.type_of(entry, class.name.range)).collect::<Vec<_>>();
        let mut body = made.body;
        for stmt in &mut body {
            ModuleBuilder::relocate_synthesized(stmt, class.name.range);
            ruff_python_ast::visitor::transformer::Transformer::visit_stmt(&EntryTypes { types: &types }, stmt);
        }
        class.body = body;
        if let Some(arguments) = &mut class.arguments {
            let is_kept = |base: &&Expr| self.program.base_named(base).is_some() || matches!(typing_name(base), Some(("Generic", _)));
            arguments.args = arguments.args.iter().filter(is_kept).cloned().collect::<Vec<_>>().into();
            arguments.keywords = Vec::new().into();
        }
    }

    /// The type of `entry`, where this class is written.
    fn type_of(&self, entry: &TypedDictEntry, range: TextRange) -> Expr {
        if self.own.contains(&entry.owner) { entry.annotation.clone() } else { name_expr(&foreign_entry_type(&entry.owner, &entry.field), range) }
    }

    /// Its entries, each with its position.
    fn entries(&self) -> impl Iterator<Item = (usize, &TypedDictEntry)> {
        self.class.entries.iter().enumerate()
    }

    /// The last name of the class, for the methods only it has.
    fn suffix(&self) -> String {
        self.name.replace('.', "_")
    }

    /// The class at its own type parameters.
    fn typed_name(&self) -> String {
        if self.class.params.is_empty() { self.name.to_owned() } else { format!("{}[{}]", self.name, self.class.params.join(", ")) }
    }

    /// The text of the class.
    fn source(&self) -> String {
        let mut text = "class Made:\n".to_owned();
        self.write_fields(&mut text);
        self.write_constructor(&mut text);
        self.write_order(&mut text);
        for (position, entry) in self.entries().filter(|(_, entry)| entry.owner == self.name && !entry.is_required) {
            self.write_optional_key(position, entry, &mut text);
        }
        for (_, entry) in self.entries().filter(|(_, entry)| entry.owner == self.name && entry.is_required) {
            self.write_shared_key(entry, &mut text);
        }
        self.write_computed_keys(&mut text);
        self.write_text(&mut text);
        self.write_equality(&mut text);
        self.write_plain(&mut text);
        text
    }

    /// Its own fields, the order of the keys and the keys it does not declare.
    fn write_fields(&self, text: &mut String) {
        for (position, entry) in self.entries().filter(|(_, entry)| entry.owner == self.name) {
            let ty = entry_type(position);
            let _ = match (entry.is_required, &entry.flag) {
                (true, _) => writeln!(text, "    {}: {ty}", entry.field),
                (false, None) => writeln!(text, "    {}: {ty} | None", entry.field),
                (false, Some(flag)) => writeln!(text, "    {}: {ty} | None\n    {flag}: bool", entry.field),
            };
        }
        if self.class.bases.is_empty() {
            text.push_str("    smelt_order: list[str] | None\n");
            if self.program.has_dynamic {
                text.push_str("    smelt_rest: dict[str, object] | None\n");
            }
        }
    }

    /// `__init__`, which takes the value of each key.
    fn write_constructor(&self, text: &mut String) {
        let mut required = String::new();
        let mut optional = String::new();
        let mut stores = String::new();
        for (position, entry) in self.entries() {
            let (field, ty) = (&entry.field, entry_type(position));
            if entry.is_required {
                let _ = write!(required, ", {field}: {ty}");
            } else {
                let _ = write!(optional, ", {field}: {ty} | None = None");
            }
            let _ = writeln!(stores, "        self.{field} = {field}");
            if let Some(flag) = &entry.flag {
                let _ = write!(optional, ", {flag}: bool = False");
                let _ = writeln!(stores, "        self.{flag} = {flag}");
            }
        }
        let (rest, rest_store) = if self.program.has_dynamic { (", smelt_rest: dict[str, object] | None = None", "        self.smelt_rest = smelt_rest\n") } else { ("", "") };
        let _ = write!(text, "    def __init__(self{required}{optional}, smelt_order: list[str] | None = None{rest}) -> None:\n{stores}        self.smelt_order = smelt_order\n{rest_store}");
    }

    /// Whether the dictionary has the key of `entry`, as text.
    fn has(entry: &TypedDictEntry) -> String {
        entry.flag.as_ref().map_or_else(|| format!("self.{} is not None", entry.field), |flag| format!("self.{flag}"))
    }

    /// The keys, their number, and whether one is there.
    fn write_order(&self, text: &mut String) {
        let mut required = Vec::new();
        let mut added = String::new();
        let mut count = String::new();
        let mut found = String::new();
        for (_, entry) in self.entries() {
            let key = python_text(&entry.key);
            if entry.is_required {
                let _ = writeln!(found, "        if key == {key}:\n            return True");
                if added.is_empty() {
                    required.push(key);
                    continue;
                }
                let _ = writeln!(added, "        keys.append({key})");
                required.push(String::new());
                continue;
            }
            let has = Self::has(entry);
            let _ = writeln!(found, "        if key == {key}:\n            return {has}");
            let _ = writeln!(added, "        if {has}:\n            keys.append({key})");
            let _ = writeln!(count, "        if {has}:\n            count += 1");
        }
        let first = required.iter().filter(|key| !key.is_empty()).cloned().collect::<Vec<_>>().join(", ");
        let (rest_count, rest_found) = if self.program.has_dynamic {
            ("        rest = self.smelt_rest\n        if rest is not None:\n            count += len(rest)\n", "        rest = self.smelt_rest\n        return rest is not None and key in rest\n")
        } else {
            ("", "        return False\n")
        };
        let _ = writeln!(
            text,
            "    def ordered_keys(self) -> list[str]:\n        order = self.smelt_order\n        if order is not None:\n            return order.copy()\n        keys: list[str] = [{first}]\n{added}        return keys"
        );
        let _ = writeln!(text, "    def __len__(self) -> int:\n        count = {}\n{count}{rest_count}        return count", required.len());
        let _ = write!(text, "    def __contains__(self, key: str) -> bool:\n{found}{rest_found}");
        if self.class.bases.is_empty() {
            text.push_str("    def __iter__(self) -> Iterator[str]:\n        return iter(self.ordered_keys())\n");
            text.push_str("    def add_key(self, key: str) -> None:\n        order = self.ordered_keys()\n        order.append(key)\n        self.smelt_order = order\n");
        }
    }

    /// When the key at `position`, added last, is not where the declared order has it,
    /// as text: another order is written down, or a later key is there. `None` where
    /// that is always so, or where a class made of this one may have later keys.
    fn moves_when_added(&self, position: usize) -> Option<String> {
        let mut classes = self.program.classes.values();
        if classes.any(|class| class.bases.iter().any(|base| base == self.name)) {
            return None;
        }
        let mut test = "self.smelt_order is not None".to_owned();
        for (_, later) in self.entries().skip(position.saturating_add(1)) {
            if later.is_required {
                return None;
            }
            let _ = write!(test, " or {}", Self::has(later));
        }
        Some(test)
    }

    /// The statements of a method that takes each key there in its order, as text:
    /// `taken` says what it does with a key, `rest` with one that is not declared,
    /// and `end` what it answers. Without an order written down, the keys come as
    /// they are declared and none is looked for.
    fn each_key(&self, taken: impl Fn(&TypedDictEntry) -> String, rest: &str, end: &str) -> String {
        let mut declared = String::new();
        let mut ordered = String::new();
        for (_, entry) in self.entries() {
            let store = taken(entry);
            let is_there = Self::has(entry);
            let _ = if entry.is_required { writeln!(declared, "            {store}") } else { writeln!(declared, "            if {is_there}:\n                {store}") };
            let narrows = if entry.is_required || entry.flag.is_some() { String::new() } else { format!(" and {is_there}") };
            let _ = writeln!(ordered, "            if key == {}{narrows}:\n                {store}\n                continue", python_text(&entry.key));
        }
        if self.program.has_dynamic {
            let _ = writeln!(ordered, "            rest = self.smelt_rest\n            if rest is not None:\n                {rest}");
        }
        if ordered.is_empty() {
            ordered.push_str("            continue\n");
        }
        format!("        order = self.smelt_order\n        if order is None:\n{declared}            {end}\n        for key in order:\n{ordered}        {end}\n")
    }

    /// The read, the store and the removal of a key that may be missing.
    fn write_optional_key(&self, position: usize, entry: &TypedDictEntry, text: &mut String) {
        let (field, key, ty) = (&entry.field, python_text(&entry.key), entry_type(position));
        let lacks = entry.flag.as_ref().map_or_else(|| format!("self.{field} is None"), |flag| format!("not self.{flag}"));
        if self.program.is_used(KeyUse::Read, &entry.key) {
            let _ = writeln!(text, "    def get_{field}(self) -> {ty}:");
            text.push_str(&entry.flag.as_ref().map_or_else(
                || format!("        found = self.{field}\n        if found is None:\n            raise KeyError({key})\n        return found\n"),
                |flag| format!("        if not self.{flag}:\n            raise KeyError({key})\n        return self.{field}\n"),
            ));
        }
        let mark = |held: &str| entry.flag.as_ref().map_or_else(String::new, |flag| format!("        self.{flag} = {held}\n"));
        if self.program.is_used(KeyUse::Store, &entry.key) {
            let moves = self.moves_when_added(position).map_or_else(String::new, |test| format!(" and ({test})"));
            let _ = write!(text, "    def set_{field}(self, value: {ty}) -> None:\n        if {lacks}{moves}:\n            self.add_key({key})\n        self.{field} = value\n{}", mark("True"));
        }
        if self.program.is_used(KeyUse::Delete, &entry.key) {
            let _ = write!(
                text,
                "    def remove_{field}(self) -> None:\n        if {lacks}:\n            raise KeyError({key})\n        order = self.smelt_order\n        if order is not None:\n            order.remove({key})\n        self.{field} = None\n{}",
                mark("False")
            );
        }
    }

    /// The read and the store of a key every dictionary of this class has, by the
    /// methods of the classes where it may be missing: a union has both.
    fn write_shared_key(&self, entry: &TypedDictEntry, text: &mut String) {
        let may_be_missing = self.program.classes.values().any(|class| class.entry(&entry.key).is_some_and(|other| !other.is_required));
        let Some(position) = self.class.entries.iter().position(|own| own.key == entry.key).filter(|_| may_be_missing) else {
            return;
        };
        let (field, ty) = (&entry.field, entry_type(position));
        if self.program.is_used(KeyUse::Read, &entry.key) {
            let _ = writeln!(text, "    def get_{field}(self) -> {ty}:\n        return self.{field}");
        }
        if self.program.is_used(KeyUse::Store, &entry.key) {
            let _ = writeln!(text, "    def set_{field}(self, value: {ty}) -> None:\n        self.{field} = value");
        }
    }

    /// The read, the store and the removal of a key only running tells.
    fn write_computed_keys(&self, text: &mut String) {
        let suffix = self.suffix();
        if self.program.computed.contains(&KeyUse::Read) && !self.class.entries.is_empty() {
            let types = (0..self.class.entries.len()).map(entry_type).collect::<Vec<_>>().join(" | ");
            let reads = self.entries().map(|(_, entry)| {
                let read = if entry.is_required { entry.field.clone() } else { format!("get_{}()", entry.field) };
                format!("        if key == {}:\n            return self.{read}\n", python_text(&entry.key))
            });
            let _ = writeln!(text, "    def item_of_{suffix}(self, key: str) -> {types}:\n{}        raise KeyError(key)", reads.collect::<String>());
        }
        if self.program.computed.contains(&KeyUse::Store) {
            let stores = self.entries().map(|(_, entry)| {
                let store = if entry.is_required { format!("self.{} = value", entry.field) } else { format!("self.set_{}(value)", entry.field) };
                format!("        if key == {}:\n            {store}\n            return\n", python_text(&entry.key))
            });
            let rest = if self.program.has_dynamic {
                "        rest = self.smelt_rest\n        if rest is None:\n            rest = {}\n            self.smelt_rest = rest\n        if key not in rest:\n            self.add_key(key)\n        rest[key] = value\n"
            } else {
                "        raise TypeError(key)\n"
            };
            let _ = write!(text, "    def set_item_of_{suffix}(self, key: str, value: object) -> None:\n{}{rest}", stores.collect::<String>());
        }
        if self.program.computed.contains(&KeyUse::Delete) {
            let removals = self.entries().filter(|(_, entry)| !entry.is_required).map(|(_, entry)| format!("        if key == {}:\n            self.remove_{}()\n            return\n", python_text(&entry.key), entry.field));
            let _ = writeln!(text, "    def remove_item_of_{suffix}(self, key: str) -> None:\n{}        raise KeyError(key)", removals.collect::<String>());
        }
    }

    /// `__repr__`: the text of the dictionary.
    fn write_text(&self, text: &mut String) {
        let shown = |entry: &TypedDictEntry| format!("shown.append({} + repr(self.{}))", python_text(&format!("{}: ", python_text(&entry.key))), entry.field);
        let keys = self.each_key(shown, "shown.append(repr(key) + \": \" + repr(rest[key]))", "return \"{\" + \", \".join(shown) + \"}\"");
        let _ = write!(text, "    def __repr__(self) -> str:\n        shown: list[str] = []\n{keys}");
    }

    /// `__eq__`, which compares the values key by key, in any order.
    fn write_equality(&self, text: &mut String) {
        let name = self.name;
        // An instance at other type arguments is of another type here.
        if !self.class.params.is_empty() {
            text.push_str("    def __eq__(self, other: object) -> bool:\n        return self.as_dict() == other\n");
            return;
        }
        // Another class may be made of this one, or this one of another.
        let other = if self.class.bases.is_empty() { "False" } else { "NotImplemented" };
        let mut tests = String::new();
        for (_, entry) in self.entries() {
            let compared = std::iter::once(&entry.field).chain(entry.flag.as_ref());
            for field in compared {
                let _ = write!(tests, " and self.{field} == other.{field}");
            }
        }
        if self.program.has_dynamic {
            tests.push_str(" and self.smelt_rest == other.smelt_rest");
        }
        let _ = writeln!(text, "    def __eq__(self, other: object) -> bool:\n        if not isinstance(other, {name}):\n            return {other}\n        return len(self) == len(other){tests}");
    }

    /// `joined_keys`, `keys` with each one once, for a dictionary made of others.
    fn write_joined_keys(text: &mut String) {
        text.push_str("    def joined_keys(self, keys: list[str]) -> list[str]:\n        joined: list[str] = []\n        for key in keys:\n            if key not in joined:\n                joined.append(key)\n        return joined\n");
    }

    /// The copy as a plain dictionary, and the dictionary read from one.
    fn write_plain(&self, text: &mut String) {
        if self.program.has_dynamic || self.program.has_plain || !self.class.params.is_empty() {
            let made = |entry: &TypedDictEntry| format!("made[{}] = self.{}", python_text(&entry.key), entry.field);
            let keys = self.each_key(made, "made[key] = rest[key]", "return made");
            let _ = write!(text, "    def as_dict(self) -> dict[str, object]:\n        made: dict[str, object] = {{}}\n{keys}");
        }
        if self.program.has_dynamic {
            self.write_reader(text);
            self.write_dynamic_reads(text);
        }
        if self.program.has_plain {
            if self.class.bases.is_empty() {
                Self::write_joined_keys(text);
            }
            let given = self.entries().flat_map(|(_, entry)| std::iter::once(&entry.field).chain(entry.flag.as_ref())).flat_map(|field| [field.as_str(), "=self.", field, ", "]).collect::<String>();
            let rest = if self.program.has_dynamic { ", smelt_rest=None if rest is None else rest.copy()" } else { "" };
            let read = if self.program.has_dynamic { "        rest = self.smelt_rest\n" } else { "" };
            let _ = writeln!(
                text,
                "    def copy_of_{}(self) -> \"{}\":\n        order = self.smelt_order\n{read}        return {}({given}smelt_order=None if order is None else order.copy(){rest})",
                self.suffix(),
                self.typed_name(),
                self.name
            );
        }
    }

    /// `key_at` and `item_at`, by which a dictionary of no static type reads this one.
    fn write_dynamic_reads(&self, text: &mut String) {
        text.push_str("    def key_at(self, index: int) -> str:\n        order = self.smelt_order\n        if order is not None:\n            return order[index]\n");
        // Each key has its place where none can be missing.
        if self.entries().all(|(_, entry)| entry.is_required) {
            for (position, (_, entry)) in self.entries().enumerate() {
                let _ = writeln!(text, "        if index == {position}:\n            return {}", python_text(&entry.key));
            }
            text.push_str("        raise IndexError(index)\n");
        } else {
            text.push_str("        return self.ordered_keys()[index]\n");
        }
        text.push_str("    def item_at(self, key: str) -> object:\n");
        for (_, entry) in self.entries() {
            let key = python_text(&entry.key);
            let presence = if entry.is_required { String::new() } else { format!(" and {}", Self::has(entry)) };
            let _ = writeln!(text, "        if key == {key}{presence}:\n            return self.{}", entry.field);
        }
        text.push_str("        rest = self.smelt_rest\n        if rest is not None:\n            return rest[key]\n        raise KeyError(key)\n");
    }

    /// `take_entries`, which raises for a key that is missing or a value of another type
    /// before it stores any.
    fn write_reader(&self, text: &mut String) {
        // The order the class declares, with every key there, is not written down.
        let mut walk = String::from("        place = 0\n        is_declared = True\n        rest: dict[str, object] | None = None\n        for key in given:\n");
        for (place, (_, entry)) in self.entries().enumerate() {
            let branch = if place == 0 { "if" } else { "elif" };
            let _ = writeln!(walk, "            {branch} key == {}:\n                is_declared = is_declared and place == {place}", python_text(&entry.key));
        }
        let (indent, count) = if self.class.entries.is_empty() { ("            ", 0) } else { walk.push_str("            else:\n"); ("                ", self.class.entries.len()) };
        let _ = write!(text, "    def take_entries(self, given: dict[str, object]) -> None:\n{walk}{indent}is_declared = False\n{indent}if rest is None:\n{indent}    rest = {{}}\n{indent}rest[key] = given[key]\n            place += 1\n");
        let mut stores = String::new();
        for (position, entry) in self.entries() {
            let (field, key, ty) = (&entry.field, python_text(&entry.key), entry_type(position));
            let _ = writeln!(stores, "        self.{field} = new_{field}");
            if entry.is_required {
                let _ = writeln!(text, "        new_{field}: {ty} = given[{key}]");
                continue;
            }
            let _ = writeln!(text, "        new_{field}: {ty} | None = None\n        if {key} in given:\n            new_{field} = given[{key}]");
            match &entry.flag {
                Some(flag) => stores.extend(["        self.", flag, " = ", &key, " in given\n"]),
                None => text.extend(["            if new_", field, " is None:\n                raise TypeError(", &key, ")\n"]),
            }
        }
        let _ = writeln!(text, "{stores}        self.smelt_order = None if is_declared and place == {count} else [key for key in given]\n        self.smelt_rest = rest");
    }
}

/// The `str` literal, or the `repr`, of `text`.
fn python_text(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut shown = String::from(quote);
    for part in text.chars() {
        match part {
            '\\' => shown.push_str("\\\\"),
            '\n' => shown.push_str("\\n"),
            '\r' => shown.push_str("\\r"),
            '\t' => shown.push_str("\\t"),
            _ if part == quote => shown.extend(['\\', part]),
            _ => shown.push(part),
        }
    }
    shown.push(quote);
    shown
}
