// `isinstance(value, P)` and `case P():` of a `typing.runtime_checkable` protocol.
// Included into lowering.rs via include!, so this file uses plain comments.
//
//     @runtime_checkable
//     class Walks(Protocol):
//         def walk(self) -> str: ...
//
//     isinstance(who, Walks)      # does `who` have an attribute `walk`?
//
// CPython looks for an attribute of each name, whatever its type. The names an
// instance has are those of its class, and every class of the program is known, so
// the protocol stands for the topmost classes that have them all and for the builtin
// types that do.

/// A protocol of the program that a test names.
#[derive(Clone)]
struct TestedProtocol {
    /// Its name among the program's classes.
    name: String,
    /// What its instances are of.
    targets: Vec<PyInstanceTarget>,
}

/// The builtin types that a test can name.
const BUILTIN_TARGETS: &[(&str, PyInstanceTarget)] = &[
    ("int", PyInstanceTarget::Int),
    ("float", PyInstanceTarget::Float),
    ("str", PyInstanceTarget::Str),
    ("list", PyInstanceTarget::List),
    ("dict", PyInstanceTarget::Dict),
    ("set", PyInstanceTarget::Set),
    ("frozenset", PyInstanceTarget::FrozenSet),
    ("tuple", PyInstanceTarget::Tuple),
];

impl ClassSketch {
    /// Whether an instance has the attribute `name` by what this class says.
    ///
    /// One that is only declared (`side: float`) is there once a method stores it,
    /// or the constructor `@dataclass` writes. A named tuple has every one it declares.
    fn gives_attribute(&self, name: &str) -> bool {
        let is_built = |base: &str| self.bases.iter().any(|written| written == base);
        self.valued.contains(name)
            || self.stored.contains(name)
            || self.has_function(name)
            || self.fields.get(name) == Some(&true)
            || is_built("NamedTuple") && self.declared.contains(name)
            || ["Enum", "IntEnum", "StrEnum", "Flag", "IntFlag"].into_iter().any(is_built) && matches!(name, "name" | "value")
    }

    /// The attributes a protocol asks for.
    fn asked_attributes(&self) -> impl Iterator<Item = &str> {
        self.valued.iter().chain(&self.declared).map(String::as_str).chain(self.functions.iter().map(|function| function.name.as_str()))
    }
}

impl ProgramClasses {
    /// The topmost classes whose instances are ones of `protocol`, in the order of
    /// their names, and the builtin types whose values are.
    fn instances_of_protocol(&self, protocol: &str) -> (Vec<String>, Vec<PyInstanceTarget>) {
        let hierarchy = self.hierarchy();
        let asked: std::collections::BTreeSet<&str> = self.sketches_above(protocol).flat_map(ClassSketch::asked_attributes).collect();
        let is_instance = |class: &str| {
            hierarchy.mro(class).iter().any(|above| above == protocol)
                || asked.iter().all(|&name| smelt_stdlib::py_builtin_attributes::is_object_attribute(name) || self.sketches_above(class).any(|sketch| sketch.gives_attribute(name)))
        };
        let mut classes: Vec<String> = self.sketches.iter().filter(|(name, sketch)| !sketch.is_protocol() && is_instance(name)).map(|(name, _)| name.clone()).collect();
        classes.sort();
        let topmost = classes.iter().filter(|class| !hierarchy.mro(class).iter().any(|above| above != *class && classes.contains(above))).cloned().collect();
        let is_builtin = |builtin: &str| asked.iter().all(|name| smelt_stdlib::py_builtin_attributes::is_builtin_attribute(builtin, name));
        let builtins = BUILTIN_TARGETS.iter().filter(|(name, _)| is_builtin(name)).map(|&(_, target)| target).collect();
        (topmost, builtins)
    }
}

impl ModuleBuilder<'_> {
    /// The protocol that `expr` names, with what a test for it asks. One that
    /// describes a function is a function's type here, and no class.
    fn tested_protocol(&mut self, expr: &Expr) -> Option<TestedProtocol> {
        let item = match expr {
            Expr::Name(name) => self.items.get(name.id.as_str()).copied(),
            Expr::Attribute(attribute) => self.module_member_item(attribute),
            _ => None,
        };
        let name = match (item.map(|found| self.item_ref(found)), expr) {
            (Some(Item::Interface(interface)), _) => self.ctx.krate.symbols.get(interface.name)?.to_owned(),
            // One this module defines further down.
            (None, Expr::Name(name)) if !self.program_binds_name(name.id.as_str()) && self.module_class_bases.iter().any(|(class, _)| class == name.id.as_str()) => {
                name.id.as_str().to_owned()
            }
            _ => return None,
        };
        let program = std::rc::Rc::clone(&self.program_classes);
        if !program.sketches.get(&name)?.is_protocol() || self.callable_protocols.contains_key(&name) {
            return None;
        }
        let (classes, mut targets) = program.instances_of_protocol(&name);
        targets.extend(classes.iter().map(|class| PyInstanceTarget::Class(self.intern_name(class))));
        Some(TestedProtocol { name, targets })
    }

    /// The type of a value found to be one of `protocol`, where the program has
    /// lowered it and it has no type parameters, about which a test says nothing.
    fn protocol_type(&mut self, protocol: &TestedProtocol) -> Option<TypeId> {
        let name = self.intern_name(&protocol.name);
        let is_plain = self.ctx.krate.items.iter().any(|item| matches!(item, Item::Interface(found) if found.name == name && found.type_params.is_empty()));
        is_plain.then(|| self.intern_type(Type::Class { name, args: Vec::new() }))
    }

    /// Whether a value of type `ty` has the attribute `name` by that type.
    fn has_attribute(&mut self, ty: TypeId, name: &str) -> bool {
        let attribute = self.intern_name(name);
        self.field_type(ty, attribute).is_ok()
            || matches!(self.ctx.krate.types.get(ty), Some(&Type::Class { name: class, .. }) if self.member_signatures(class).iter().any(|(_, signature)| signature.name == attribute))
    }

    /// Whether `attribute` reads a member that the type of its local has, whatever
    /// a test found the local to be.
    fn reads_own_member(&mut self, attribute: &ruff_python_ast::ExprAttribute, body: &Body) -> bool {
        let Expr::Name(name) = attribute.value.as_ref() else {
            return false;
        };
        let Some(&local) = self.scope.locals.get(name.id.as_str()) else {
            return false;
        };
        let ty = Self::local_ty(body, local);
        (!self.tests_at_run_time(ty) || self.holds_protocol_value(ty)) && self.has_attribute(ty, attribute.attr.as_str())
    }
}
