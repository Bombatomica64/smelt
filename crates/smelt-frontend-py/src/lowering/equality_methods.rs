// The methods that answer `==` for the classes that write `__eq__`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `a == b` runs `a.__eq__(b)`, or `b.__eq__(a)` first when the class of `b` is
// below that of `a`; the other one when that returns `NotImplemented`; and
// whether the two are one object when both do. `!=` is its negation. `in`,
// `index`, `count`, `remove` and the `==` of a container take an item that is
// the other for equal, then ask the same.
//
// An `__eq__` takes any object, so it starts by asking what it was given. Where
// both operands are of related classes that is known, and a Rust port would
// write `fn eq(&self, other: &Self)`. So each class of a family, the classes
// related to one that writes an `__eq__`, gets as Python source:
//
// * `__smelt_eq`: its `__eq__` with `other` at the type of the topmost class.
//   A test that this type decides is gone with the branch it rules out.
//   `NotImplemented` is `None`. A `@dataclass` gets the one it generates;
// * `__smelt_covers`: whether `other` is an instance of its class, by which two
//   instances find which is below the other;
// * `__smelt_equals`, on the topmost class: the whole answer above.
//
// A family with no single topmost class, or a generic one, has `object` for the
// type of `other` and an `__smelt_equals` on each class.
//
// A dataclass one of whose compared attributes an instance may be without gets
// them too: its `==` reads the attribute, which raises.

/// A class's `__eq__` for an operand of its family.
const TYPED_EQ: &str = "__smelt_eq";
/// Whether an operand is an instance of a class.
const COVERS: &str = "__smelt_covers";
/// The `==` of two instances of a family.
const EQUALS: &str = "__smelt_equals";

/// How a class answers `==` by what it says itself.
enum OwnEquality<'a> {
    /// By the `__eq__` it writes.
    Written(&'a StmtFunctionDef),
    /// By the fields `@dataclass` compares.
    Fields,
}

/// The classes related to one whose `==` runs a method.
#[derive(Debug)]
struct EqualityFamily {
    /// All of them.
    classes: std::collections::BTreeSet<String>,
    /// The topmost ones.
    tops: Vec<String>,
    /// Whether there is one class in all.
    is_alone: bool,
    /// Whether some `__eq__` of the family may return `NotImplemented`.
    may_decline: bool,
    /// Whether its instances are values of a builtin type too, a named tuple's or an
    /// `IntEnum`'s: what declines to compare one with such a value leaves it to that
    /// type.
    is_builtin_value: bool,
}

/// A dataclass field.
#[derive(Debug, Clone)]
struct ComparedField {
    /// Its name.
    name: String,
    /// Whether the generated `__eq__` compares it.
    is_compared: bool,
    /// Whether the generated `__hash__` hashes it: as `field(hash=..)` says,
    /// else when it is compared.
    is_hashed: bool,
}

/// The fields `class`, a dataclass, declares.
fn declared_compared_fields(class: &StmtClassDef) -> Vec<ComparedField> {
    let field = |stmt: &Stmt| {
        let Stmt::AnnAssign(StmtAnnAssign { target, annotation, value, .. }) = stmt else {
            return None;
        };
        if is_class_only(annotation) || is_init_only(annotation) || last_name(annotation) == Some("KW_ONLY") {
            return None;
        }
        let options = value.as_deref().and_then(|given| match given {
            Expr::Call(call) if last_name(&call.func) == Some("field") => Some(call),
            _ => None,
        });
        let is_compared = !options.is_some_and(|call| is_keyword_false(call, "compare"));
        let hash = options.and_then(|call| call.arguments.find_keyword("hash")).and_then(|keyword| match &keyword.value {
            Expr::BooleanLiteral(literal) => Some(literal.value),
            _ => None,
        });
        Some(ComparedField { name: expr_simple_name(target)?.to_owned(), is_compared, is_hashed: hash.unwrap_or(is_compared) })
    };
    class.body.iter().filter_map(field).collect()
}

/// Whether `function` is an `__eq__` a comparison can call: it takes the other
/// operand and answers a `bool`.
fn is_equality_method(function: &StmtFunctionDef) -> bool {
    let answers_bool = function.returns.as_deref().is_none_or(|returned| last_name(returned) == Some("bool"));
    function.name.as_str() == "__eq__"
        && function.decorator_list.is_empty()
        && !function.is_async
        && function.parameters.iter().count() == 2
        && function.parameters.vararg.is_none()
        && function.parameters.kwarg.is_none()
        && answers_bool
}

/// Whether the class `base` of Python's library leaves `==` as `object` has it.
fn is_compared_by_identity(base: &str) -> bool {
    matches!(base, "object" | "ABC" | "Generic" | "Protocol" | "Enum" | "Flag") || builtin_exception_chain(base).is_some()
}

/// Rewrites `NotImplemented` to `None`, and notes that it did.
struct Declines(std::cell::Cell<bool>);

impl ruff_python_ast::visitor::transformer::Transformer for Declines {
    fn visit_expr(&self, expr: &mut Expr) {
        if matches!(expr, Expr::Name(name) if name.id.as_str() == "NotImplemented") {
            self.0.set(true);
            *expr = Expr::NoneLiteral(ruff_python_ast::ExprNoneLiteral { range: expr.range(), node_index: ruff_python_ast::AtomicNodeIndex::NONE });
        }
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
    }
}

/// Gives the names of a template what they stand for.
struct TemplateNames<'a>(&'a [(&'a str, &'a str)]);

impl ruff_python_ast::visitor::transformer::Transformer for TemplateNames<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        if let Expr::Name(name) = expr
            && let Some((_, meant)) = self.0.iter().find(|(written, _)| *written == name.id.as_str())
        {
            name.id = (*meant).into();
        }
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
    }
}

/// What a body's tests of one parameter's class come to where that class is
/// known.
struct KnownOperand<'a> {
    /// The parameter.
    name: &'a str,
    /// The class every value it takes is an instance of, `None` for values that
    /// are instances of no class in `family`.
    class: Option<&'a str>,
    /// The classes related to the one that compares.
    family: &'a std::collections::BTreeSet<String>,
    /// The classes of the program.
    program: &'a ProgramClasses,
}

impl KnownOperand<'_> {
    /// Whether `test` holds, when the class decides it.
    fn decides(&self, test: &Expr) -> Option<bool> {
        match test {
            Expr::UnaryOp(unary) if unary.op == RuffUnaryOp::Not => self.decides(&unary.operand).map(|holds| !holds),
            Expr::Call(call) if last_name(&call.func) == Some("isinstance") => {
                let [Expr::Name(tested), classes] = call.arguments.args.as_ref() else {
                    return None;
                };
                if tested.id.as_str() != self.name {
                    return None;
                }
                self.is_instance_of(classes)
            }
            // The class of a value of no related class is another one.
            Expr::Compare(compare) if self.family.len() == 1 || self.class.is_none() => {
                let ([op], [right]) = (compare.ops.as_ref(), compare.comparators()) else {
                    return None;
                };
                let holds = matches!(op, CmpOp::Is | CmpOp::Eq) == self.class.is_some();
                (matches!(op, CmpOp::Is | CmpOp::Eq | CmpOp::IsNot | CmpOp::NotEq) && self.names_one_class(compare.first_operand(), right)).then_some(holds)
            }
            _ => None,
        }
    }

    /// Whether it is an instance of `classes`, a class or a tuple of some.
    fn is_instance_of(&self, classes: &Expr) -> Option<bool> {
        match (classes, self.class) {
            (Expr::Tuple(tuple), _) => {
                let mut answers = tuple.elts.iter().map(|class| self.is_instance_of(class));
                let is_one = answers.clone().any(|answer| answer == Some(true));
                (is_one || answers.all(|answer| answer == Some(false))).then_some(is_one)
            }
            (Expr::Name(name), Some(class)) => {
                let is_own = name.id.as_str() == class;
                (is_own || self.is_unrelated(name.id.as_str())).then_some(is_own)
            }
            (Expr::Name(name), None) => self.family.contains(name.id.as_str()).then_some(false),
            _ => None,
        }
    }

    /// Whether no instance of `class` is one of a class of the family: a class below both
    /// would be of the family, and `class` with it. A protocol takes any object.
    fn is_unrelated(&self, class: &str) -> bool {
        !self.family.contains(class) && self.program.sketches.get(class).is_some_and(|sketch| !sketch.is_protocol())
    }

    /// Whether `left` and `right` are the classes of the two operands, one of
    /// them of `self`: `type(self)`, `other.__class__`.
    fn names_one_class(&self, left: &Expr, right: &Expr) -> bool {
        let of = |expr: &Expr| match expr {
            Expr::Call(call) if last_name(&call.func) == Some("type") && call.arguments.args.len() == 1 => call.arguments.args.first().and_then(expr_simple_name).map(str::to_owned),
            Expr::Attribute(attribute) if attribute.attr.as_str() == "__class__" => expr_simple_name(&attribute.value).map(str::to_owned),
            _ => None,
        };
        matches!((of(left), of(right)), (Some(one), Some(other)) if one != other && [one.as_str(), other.as_str()].iter().all(|name| [self.name, "self"].contains(name)))
    }

    /// Whether `statements`, the body of an `__eq__`, answer no value of the
    /// kind this is with anything but `False` or `NotImplemented`.
    fn never_equal(&self, statements: &[Stmt]) -> bool {
        let kept = self.reachable(statements);
        let mut told = kept.iter().filter(|statement| !matches!(statement, Stmt::Expr(text) if text.value.is_string_literal_expr()));
        let (Some(Stmt::Return(answer)), None) = (told.next(), told.next()) else {
            return false;
        };
        let first = |value: &Expr| match value {
            Expr::BoolOp(all) if all.op == BoolOp::And => all.values.first().cloned(),
            other => Some(other.clone()),
        };
        answer.value.as_deref().and_then(first).is_some_and(|value| {
            self.decides(&value) == Some(false)
                || matches!(&value, Expr::BooleanLiteral(literal) if !literal.value)
                || matches!(&value, Expr::Name(name) if name.id.as_str() == "NotImplemented")
        })
    }

    /// `statements` without the branches the class rules out.
    fn reachable(&self, statements: &[Stmt]) -> Vec<Stmt> {
        let mut kept = Vec::new();
        for statement in statements {
            match statement {
                Stmt::If(branch) if self.decides(&branch.test) == Some(true) => kept.extend(self.reachable(&branch.body)),
                Stmt::If(branch) if self.decides(&branch.test) == Some(false) && branch.elif_else_clauses.is_empty() => {}
                Stmt::If(branch) if self.decides(&branch.test) == Some(false) && matches!(branch.elif_else_clauses.as_slice(), [only] if only.test.is_none()) => {
                    kept.extend(branch.elif_else_clauses.iter().flat_map(|clause| self.reachable(&clause.body)));
                }
                other => kept.push(other.clone()),
            }
            if matches!(kept.last(), Some(Stmt::Return(_) | Stmt::Raise(_))) {
                break;
            }
        }
        kept
    }
}

impl ClassSketch {
    /// How it answers `==` by what it says itself.
    fn own_equality(&self) -> Option<OwnEquality<'_>> {
        let written = self.functions.iter().rev().find(|function| function.name.as_str() == "__eq__");
        written.map_or_else(
            || self.generated.equality.then_some(OwnEquality::Fields),
            |function| is_equality_method(function).then_some(OwnEquality::Written(function)),
        )
    }

    /// Whether it is a protocol, which has no instances of its own.
    fn is_protocol(&self) -> bool {
        self.bases.iter().any(|base| base == "Protocol")
    }
}

impl ProgramClasses {
    /// The fields of the dataclass `class`, those of the dataclasses above it
    /// first.
    fn dataclass_fields(&self, class: &str) -> Vec<ComparedField> {
        let mut fields: Vec<ComparedField> = Vec::new();
        for sketch in self.hierarchy().mro(class).iter().rev().filter_map(|above| self.sketches.get(above)) {
            for field in &sketch.dataclass_fields {
                match fields.iter_mut().find(|known| known.name == field.name) {
                    Some(known) => known.clone_from(field),
                    None => fields.push(field.clone()),
                }
            }
        }
        fields
    }

    /// The fields the `__eq__` that `@dataclass` generates for `class` compares.
    fn compared_names(&self, class: &str) -> Vec<String> {
        self.dataclass_fields(class).into_iter().filter(|field| field.is_compared).map(|field| field.name).collect()
    }

    /// The fields the `__hash__` that `@dataclass` generates for `class` hashes.
    fn hashed_names(&self, class: &str) -> Vec<String> {
        self.dataclass_fields(class).into_iter().filter(|field| field.is_hashed).map(|field| field.name).collect()
    }

    /// Whether the `__eq__` of `class` is the one `@dataclass` makes, which hides
    /// one that is written above it.
    fn compares_by_fields(&self, class: &str) -> bool {
        let own = self.hierarchy().mro(class).iter().find_map(|above| self.sketches.get(above)?.own_equality());
        matches!(own, Some(OwnEquality::Fields))
    }

    /// The classes `class` is related to, itself included.
    fn equality_relatives(&self, class: &str) -> std::collections::BTreeSet<String> {
        let mut found = std::collections::BTreeSet::new();
        let mut pending = vec![class.to_owned()];
        while let Some(next) = pending.pop() {
            if self.sketches.get(&next).is_none_or(ClassSketch::is_protocol) || !found.insert(next.clone()) {
                continue;
            }
            pending.extend(self.hierarchy().mro(&next).iter().chain(self.hierarchy().below(&next)).cloned());
        }
        found
    }

    /// Whether the `__eq__` of `class` is one the program has, or that of `object`: a
    /// base the program does not define gives it none before one that it writes.
    fn knows_equality(&self, class: &str) -> bool {
        let told = |sketch: &ClassSketch| if sketch.own_equality().is_some() { Some(true) } else { self.has_builtin_equality(sketch).then_some(false) };
        self.sketches_above(class).find_map(told).unwrap_or(true)
    }

    /// Whether `sketch` has a base outside the program with a `==` of its own.
    fn has_builtin_equality(&self, sketch: &ClassSketch) -> bool {
        !sketch.bases.iter().all(|base| self.hierarchy().written.contains_key(base) || is_compared_by_identity(base))
    }

    /// Whether the `==` that the class `name` gives itself runs a method.
    fn runs_equality(&self, name: &str) -> bool {
        match self.sketches.get(name).and_then(ClassSketch::own_equality) {
            Some(OwnEquality::Written(_)) => true,
            Some(OwnEquality::Fields) => self.compared_names(name).iter().any(|field| self.may_be_unset(name, field)),
            None => false,
        }
    }

    /// Whether any class has an [`Self::equality_family`]: without one that runs a method
    /// none has.
    fn has_equality_families(&self) -> bool {
        *self.any_family.get_or_init(|| self.sketches.keys().any(|name| self.runs_equality(name)))
    }

    /// The family of `class`, when its `==` runs a method. One where some class has the
    /// `==` of a base outside the program, a named tuple or an `IntEnum`, has none.
    fn equality_family(&self, class: &str) -> Option<std::rc::Rc<EqualityFamily>> {
        if let Some(known) = self.families.borrow().get(class) {
            return known.clone();
        }
        let found = self.find_equality_family(class).map(std::rc::Rc::new);
        self.families.borrow_mut().insert(class.to_owned(), found.clone());
        found
    }

    /// [`Self::equality_family`], which every `==` of a value of `class` asks for.
    fn find_equality_family(&self, class: &str) -> Option<EqualityFamily> {
        let related = self.equality_relatives(class);
        if !related.iter().any(|name| self.runs_equality(name)) || !related.iter().all(|name| self.knows_equality(name)) {
            return None;
        }
        let is_top = |name: &&String| self.hierarchy().mro(name).iter().filter(|above| related.contains(*above)).count() == 1;
        let declines = |name: &String| match self.sketches.get(name).and_then(ClassSketch::own_equality) {
            Some(OwnEquality::Written(function)) => {
                let transformed = Declines(std::cell::Cell::new(false));
                let mut body = function.body.clone();
                ruff_python_ast::visitor::transformer::Transformer::visit_body(&transformed, &mut body);
                transformed.0.get()
            }
            _ => false,
        };
        let (tops, is_alone, may_decline) = (related.iter().filter(is_top).cloned().collect(), related.len() == 1, related.iter().any(declines));
        let is_builtin_value = related.iter().filter_map(|name| self.sketches.get(name)).any(|sketch| self.has_builtin_equality(sketch));
        Some(EqualityFamily { classes: related, tops, is_alone, may_decline, is_builtin_value })
    }
}

impl ProgramClasses {
    /// Whether `own` answers no value that is of no class of `family` with anything
    /// but `False` or `NotImplemented`, which then says that they are not equal.
    fn own_never_equals_another(&self, own: Option<&OwnEquality<'_>>, family: &EqualityFamily) -> bool {
        let Some(OwnEquality::Written(function)) = own else {
            return true;
        };
        let name = function.parameters.args.last().map_or("", |param| param.parameter.name.as_str());
        !family.is_builtin_value && !ModuleBuilder::rebinds(name, &function.body) && KnownOperand { name, class: None, family: &family.classes, program: self }.never_equal(&function.body)
    }

    /// Whether the `__eq__` for an operand of `family` is all its classes say:
    /// none takes another kind of value for equal, and the program names no
    /// `__eq__`. The one a generic class (`is_generic`) writes for any object
    /// cannot say what the items of `other` are, so naming it gives none.
    fn asks_only_relatives(&self, family: &EqualityFamily, is_generic: bool) -> bool {
        (is_generic || !self.names_equality)
            && family.classes.iter().filter_map(|class| self.sketches.get(class)).all(|sketch| self.own_never_equals_another(sketch.own_equality().as_ref(), family))
    }
}

/// The other operand of a class's comparison methods.
struct EqualityOperands {
    /// Its type in [`TYPED_EQ`] and [`COVERS`].
    compared: TypeId,
    /// The annotation that stands for that type.
    compared_name: String,
    /// The annotation of the one of [`EQUALS`].
    whole_name: String,
    /// The class all of them are of, when there is one.
    class: Option<String>,
    /// Whether the class has the [`EQUALS`] of its family.
    has_equals: bool,
}

impl ModuleBuilder<'_> {
    /// `class` with the methods that answer its `==`, or `None` when it needs
    /// none.
    fn with_equality_methods(&mut self, class: &StmtClassDef, class_name: &str, class_ty: TypeId) -> Result<Option<StmtClassDef>, SmeltError> {
        let program = std::rc::Rc::clone(&self.program_classes);
        let Some(family) = program.equality_family(class_name) else {
            return Ok(None);
        };
        let operands = self.equality_operands(&family, class_name, class_ty);
        let compared = &operands.compared_name;
        let own = program.sketches.get(class_name).and_then(ClassSketch::own_equality);
        let is_top = family.tops.iter().any(|top| top == class_name);
        let mut sources = Vec::new();
        let mut methods = Vec::new();
        match own {
            Some(OwnEquality::Written(function)) => methods.push(self.typed_equality(function, &family, &operands, class.range)?),
            Some(OwnEquality::Fields) => sources.push(Self::field_equality(&program.compared_names(class_name), &family, &operands.compared_name)),
            None if is_top => {
                sources.push(format!("def {TYPED_EQ}(self, other: {compared}) -> bool | None:\n    return True if self is other else None\n"));
                // Left out below when nothing asks it.
                sources.push("def __eq__(self, other: object) -> bool | None:\n    return True if self is other else None\n".to_owned());
            }
            None => {}
        }
        if !family.is_alone {
            sources.push(format!("def {COVERS}(self, other: {compared}) -> bool:\n    return isinstance(other, __smelt_class)\n"));
        }
        if operands.has_equals {
            sources.push(Self::whole_equality(&family, methods.first(), class_name, &operands));
        }
        for source in &sources {
            let Stmt::FunctionDef(mut method) = self.synthesized_stmt(source, class.name.range)? else {
                continue;
            };
            ruff_python_ast::visitor::transformer::Transformer::visit_body(&TemplateNames(&[("__smelt_class", class_name)]), &mut method.body);
            methods.push(method);
        }
        self.name_equality_operands(&operands, class_ty);
        let mut extended = class.clone();
        for statement in &mut extended.body {
            if let Stmt::FunctionDef(function) = statement
                && is_equality_method(function)
                && family.may_decline
            {
                self.decline_with_none(function)?;
            }
        }
        for method in &mut methods {
            method.range = TextRange::empty(class.name.range.start());
        }
        extended.body.extend(methods.into_iter().map(Stmt::FunctionDef));
        let is_generic = !self.class_params_of(class_ty).is_empty();
        if operands.class.is_some() && program.asks_only_relatives(&family, is_generic) {
            extended.body.retain(|statement| !matches!(statement, Stmt::FunctionDef(function) if function.name.as_str() == "__eq__"));
        }
        Ok(Some(extended))
    }

    /// The types the comparison methods of `class_name` take.
    fn equality_operands(&mut self, family: &EqualityFamily, class_name: &str, class_ty: TypeId) -> EqualityOperands {
        let own_name = class_name.replace('.', "_");
        let named = |compared, class, has_equals| EqualityOperands {
            compared,
            compared_name: format!("__smelt_compared_{own_name}"),
            whole_name: format!("__smelt_equal_operand_{own_name}"),
            class,
            has_equals,
        };
        if family.is_alone {
            return named(class_ty, Some(class_name.to_owned()), true);
        }
        if let [top] = family.tops.as_slice()
            && let Some(top_symbol) = self.family_top(class_ty, top)
        {
            let compared = self.own_class_type(top_symbol);
            return named(compared, Some(top.clone()), top == class_name);
        }
        let compared = self.intern_type(Type::PyValue);
        named(compared, None, true)
    }

    /// The type parameters of the class of `class_ty`.
    fn class_params_of(&self, class_ty: TypeId) -> Vec<Symbol> {
        match self.ctx.krate.types.get(class_ty) {
            Some(&Type::Class { name, .. }) => self.class_params(name),
            _ => Vec::new(),
        }
    }

    /// The class called `top` above the one of `class_ty`, when neither is
    /// generic.
    fn family_top(&self, class_ty: TypeId, top: &str) -> Option<Symbol> {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(class_ty) else {
            return None;
        };
        let mro = self.class_mro(name);
        let is_generic = mro.iter().any(|above| self.class_item_named(*above).is_some_and(|item| !item.type_params.is_empty()));
        mro.into_iter().find(|above| !is_generic && self.ctx.krate.symbols.get(*above) == Some(top))
    }

    /// How the class named `class_name` answers `==` in a container.
    fn equality_protocol(&self, class_name: &str, class_ty: TypeId) -> Option<ClassProtocol> {
        self.program_classes.equality_family(class_name)?;
        let method = [EQUALS.to_owned(), Self::equals_of_class(class_name)].iter().find_map(|name| self.class_method_dispatch(class_ty, name))?.item;
        let written = self.class_method_dispatch(class_ty, "__eq__").filter(|_| !self.program_classes.compares_by_fields(class_name)).map(|found| found.item);
        Some(ClassProtocol::Eq { method, written })
    }

    /// Let the annotations of the comparison methods stand for their types.
    fn name_equality_operands(&mut self, operands: &EqualityOperands, class_ty: TypeId) {
        let whole = if operands.class.is_some() { operands.compared } else { class_ty };
        for (name, ty) in [(&operands.compared_name, operands.compared), (&operands.whole_name, whole)] {
            self.type_aliases.insert(name.clone(), TypeAliasDef::of(ty));
        }
    }

    /// The `__eq__` `function` for an operand of the family.
    fn typed_equality(&self, function: &StmtFunctionDef, family: &EqualityFamily, operands: &EqualityOperands, range: TextRange) -> Result<StmtFunctionDef, SmeltError> {
        let mut typed = function.clone();
        typed.name.id = TYPED_EQ.into();
        let template = self.synthesized_stmt(&format!("def _(self, other: {}) -> bool: ...", operands.compared_name), range)?;
        let Some(other) = typed.parameters.args.last_mut() else {
            return Ok(typed);
        };
        if let Stmt::FunctionDef(signature) = template {
            other.parameter.annotation = signature.parameters.args.last().and_then(|param| param.parameter.annotation.clone());
            typed.returns = signature.returns;
        }
        let name = other.parameter.name.to_string();
        if let Some(class) = operands.class.as_deref()
            && !Self::rebinds(&name, &typed.body)
        {
            typed.body = KnownOperand { name: &name, class: Some(class), family: &family.classes, program: &self.program_classes }.reachable(&typed.body).into();
        }
        let declines = Declines(std::cell::Cell::new(false));
        ruff_python_ast::visitor::transformer::Transformer::visit_body(&declines, &mut typed.body);
        if declines.0.get() || !family.is_alone {
            typed.returns = Some(Box::new(self.optional_bool(range)?));
        }
        Ok(typed)
    }

    /// Whether `body` gives the name `name` another value.
    fn rebinds(name: &str, body: &[Stmt]) -> bool {
        Self::single_binding_names(&[], body).contains(name) || !Self::single_binding_names(&[name], body).contains(name)
    }

    /// The annotation `bool | None`.
    fn optional_bool(&self, range: TextRange) -> Result<Expr, SmeltError> {
        match self.synthesized_stmt("def _() -> bool | None: ...", range)? {
            Stmt::FunctionDef(StmtFunctionDef { returns: Some(returned), .. }) => Ok(*returned),
            _ => Err(SmeltError::unsupported(self.span(range), "internal: a synthesized annotation is missing")),
        }
    }

    /// Let `function`, an `__eq__`, answer `None` for `NotImplemented`.
    fn decline_with_none(&self, function: &mut StmtFunctionDef) -> Result<(), SmeltError> {
        ruff_python_ast::visitor::transformer::Transformer::visit_body(&Declines(std::cell::Cell::new(false)), &mut function.body);
        function.returns = Some(Box::new(self.optional_bool(function.range)?));
        Ok(())
    }

    /// The source of the `__eq__` `@dataclass` generates for the fields
    /// `compared`.
    fn field_equality(compared: &[String], family: &EqualityFamily, operand: &str) -> String {
        let (answer, guard) = if family.is_alone {
            ("bool", String::new())
        } else {
            (
                "bool | None",
                format!("    if not isinstance(other, __smelt_class):\n        return None\n    if not self.{COVERS}(other) or not other.{COVERS}(self):\n        return None\n"),
            )
        };
        let fields = compared.iter().map(|name| format!("self.{name} == other.{name}")).collect::<Vec<_>>().join(" and ");
        let same = if fields.is_empty() { "True".to_owned() } else { format!("self is other or ({fields})") };
        format!("def {TYPED_EQ}(self, other: {operand}) -> {answer}:\n{guard}    return {same}\n")
    }

    /// The source of the method that gives the whole answer; `own` is the
    /// class's `__eq__` for an operand of its family.
    fn whole_equality(family: &EqualityFamily, own: Option<&StmtFunctionDef>, class_name: &str, operands: &EqualityOperands) -> String {
        let name = if operands.class.is_some() { EQUALS.to_owned() } else { Self::equals_of_class(class_name) };
        let always_answers = own.is_none_or(|function| matches!(function.returns.as_deref(), Some(Expr::Name(_))));
        let body = if family.is_alone && always_answers {
            format!("    return self.{TYPED_EQ}(other)\n")
        } else if family.is_alone {
            format!("    answer = self.{TYPED_EQ}(other)\n    if answer is None:\n        answer = other.{TYPED_EQ}(self)\n    return self is other if answer is None else answer\n")
        } else {
            format!(
                "    below = self.{COVERS}(other) and not other.{COVERS}(self)\n    answer = other.{TYPED_EQ}(self) if below else self.{TYPED_EQ}(other)\n    if answer is None:\n        answer = self.{TYPED_EQ}(other) if below else other.{TYPED_EQ}(self)\n    return self is other if answer is None else answer\n"
            )
        };
        format!("def {name}(self, other: {}) -> bool:\n{body}", operands.whole_name)
    }

    /// [`EQUALS`] of `class_name`, where each class of the family has one.
    fn equals_of_class(class_name: &str) -> String {
        format!("{EQUALS}_{}", class_name.replace('.', "_"))
    }
}
