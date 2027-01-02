// A property that stands for an attribute of a class above.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// The class above reaches the attribute through a getter and a setter
// (`attribute_accessors.rs`). A class whose MRO finds a property first overrides
// both with functions that read and store the property.
//
// A protocol asks for an attribute as a value in the instance, which an instance
// with a property or without the attribute does not have. Where a class of the
// program may be such, every class with the attribute has two methods that read
// and store it, and the protocol asks for those.

/// An attribute of a class above that a property stands for.
struct OverriddenAttribute {
    /// The class that declares the attribute.
    owner: Symbol,
    /// Its name.
    name: Symbol,
    /// Its type for the instances of the class of the property, as it is kept.
    storage: TypeId,
    /// Whether it is kept as an optional: absent until the first store.
    may_be_unset: bool,
    /// The type of the property.
    read_ty: TypeId,
    /// The type its setter takes, when it has one.
    write_ty: Option<TypeId>,
}

impl ProgramClasses {
    /// Whether a class of the program has the member `name`, in its body or
    /// stored by a method.
    fn has_member(&self, name: &str) -> bool {
        self.sketches.values().any(|sketch| {
            sketch.functions.iter().any(|function| function.name.as_str() == name) || [&sketch.declared, &sketch.valued, &sketch.stored].iter().any(|names| names.contains(name))
        })
    }

    /// Whether a class of the program writes a method `name`, in whatever module
    /// it is.
    fn writes_method(&self, name: &str) -> bool {
        self.sketches.values().any(|sketch| sketch.has_function(name))
    }

    /// Whether a class of the program has a property `name`.
    fn writes_property(&self, name: &str) -> bool {
        self.sketches.values().any(|sketch| sketch.functions.iter().any(|function| function.name.as_str() == name && is_property_accessor(function, false)))
    }

    /// Whether a protocol asks for the attribute `name` as a property, or asks
    /// for it and an instance of some class may answer with a property or be
    /// without it.
    fn is_asked_of_protocols(&self, name: &str) -> bool {
        self.asked_of_protocols.get_or_init(|| {
            let (protocols, classes): (Vec<_>, Vec<_>) = self.sketches.iter().partition(|(_, sketch)| sketch.is_protocol());
            let asked = protocols.iter().flat_map(|(_, sketch)| &sketch.declared).collect::<HashSet<_>>();
            let properties = protocols.iter().flat_map(|(_, sketch)| &sketch.functions).filter(|function| is_property_accessor(function, false)).map(|function| function.name.to_string());
            let is_behind_method = |attribute: &str| {
                classes.iter().any(|(class, sketch)| {
                    let has_property = sketch.functions.iter().any(|function| function.name.as_str() == attribute && is_property_accessor(function, false));
                    has_property || (sketch.declared.contains(attribute) && self.may_be_unset(class, attribute))
                })
            };
            asked.into_iter().filter(|attribute| is_behind_method(attribute)).cloned().chain(properties).collect()
        }).contains(name)
    }

    /// Whether a value of no static type is asked for the attribute `name`.
    fn is_asked_of_values(&self, name: &str) -> bool {
        self.types.iter().any(|(_, _, types)| types.asks_untyped_for(name) || (types.compares_untyped_by(name) && self.keeps_an_equality()))
            || self.sketches.iter().filter(|(_, sketch)| sketch.may_be_generic).any(|(class, _)| {
                let is_asked = self.types.iter().any(|(_, _, types)| types.asks_generic(bare_class_name(class), name));
                is_asked && self.sketches_above(class).any(|sketch| sketch.has_attribute(name) || sketch.has_function(name) || sketch.fields.contains_key(name))
            })
    }

    /// Whether the program compares instances of some generic class that writes an
    /// `__eq__` at type arguments that differ.
    fn keeps_an_equality(&self) -> bool {
        self.sketches.iter().any(|(class, sketch)| self.is_compared_apart(class) && matches!(sketch.own_equality(), Some(OwnEquality::Written(_))))
    }

    /// Whether the program compares instances of the generic class `class` at type
    /// arguments that differ.
    fn is_compared_apart(&self, class: &str) -> bool {
        self.sketches.get(class).is_some_and(|sketch| sketch.may_be_generic) && self.types.iter().any(|(_, _, types)| types.compares_apart(bare_class_name(class)))
    }
}

impl ModuleBuilder<'_> {
    /// The attributes of the classes above `class` that its MRO finds a property
    /// for first, and that no class above gives the functions for. `own` are the
    /// properties and the fields `class` itself has.
    fn overridden_attributes(&mut self, class: (Symbol, TypeId), own: (&[smelt_hir::Descriptor], &[Field])) -> Vec<OverriddenAttribute> {
        let mro = self.class_mro(class.0);
        let mut found: HashSet<Symbol> = own.1.iter().map(|field| field.name).collect();
        let mut overridden = Vec::new();
        for (position, giver) in mro.iter().enumerate() {
            let given = if position == 0 { own.0.to_vec() } else { self.class_item_named(*giver).map_or_default(|item| item.descriptors.clone()) };
            let above_giver = if position == 0 { Vec::new() } else { self.class_mro(*giver) };
            for property in given.iter().filter(|property| !property.is_static && property.getter.is_some()) {
                if !found.insert(property.name) {
                    continue;
                }
                for &owner in mro.iter().skip(position.saturating_add(1)).filter(|owner| !above_giver.contains(owner)) {
                    let declared = self.class_item_named(owner).and_then(|item| item.fields.iter().find(|field| field.name == property.name)).map(|field| field.ty);
                    if let Some(ty) = declared {
                        overridden.push(OverriddenAttribute {
                            owner,
                            name: property.name,
                            storage: self.member_type(class.1, owner, ty),
                            may_be_unset: self.may_be_unset(owner, property.name),
                            read_ty: self.member_type(class.1, *giver, property.read_ty),
                            write_ty: property.setter.map(|_| self.member_type(class.1, *giver, property.write_ty.unwrap_or(property.read_ty))),
                        });
                    }
                }
            }
            found.extend(self.class_item_named(*giver).into_iter().flat_map(|item| &item.fields).map(|field| field.name));
        }
        overridden
    }

    /// The functions by which the classes above `class` read and store the
    /// attributes its properties stand for.
    fn property_overrides(&mut self, class: (Symbol, TypeId), own: (&[smelt_hir::Descriptor], &[Field]), span: Span) -> Result<Vec<ItemId>, SmeltError> {
        let mut functions = Vec::new();
        for attribute in self.overridden_attributes(class, own) {
            let names = crate::attribute_accessors::accessor_names(&mut self.ctx.krate, attribute.owner, attribute.name);
            for (method, stores) in [(names.getter, false), (names.setter, true)] {
                functions.push(self.property_override(class, &attribute, (method, stores), span)?);
            }
        }
        functions.extend(self.protocol_accessors(class, own, span)?);
        functions.extend(self.class_attribute_readers(class, span)?);
        Ok(functions)
    }

    /// The methods by which a protocol reads and stores the attributes `class`
    /// has of its own.
    fn protocol_accessors(&mut self, class: (Symbol, TypeId), own: (&[smelt_hir::Descriptor], &[Field]), span: Span) -> Result<Vec<ItemId>, SmeltError> {
        let mut functions = Vec::new();
        let properties = own.0.iter().filter(|property| !property.is_static && property.getter.is_some());
        let given = properties.map(|property| (property.name, property.read_ty, property.setter.map(|_| property.write_ty.unwrap_or(property.read_ty))));
        let kept = own.1.iter().map(|field| (field.name, self.stored_type(class.0, field), Some(self.stored_type(class.0, field))));
        let mut attributes = given.collect::<Vec<_>>();
        attributes.extend(kept);
        for (name, read_ty, write_ty) in attributes {
            let text = self.ctx.krate.symbols.get(name).unwrap_or_default();
            if !self.program_classes.is_asked_of_protocols(text) && !self.program_classes.is_asked_of_values(text) {
                continue;
            }
            let attribute = OverriddenAttribute { owner: class.0, name, storage: read_ty, may_be_unset: false, read_ty, write_ty };
            let accessors = crate::protocol_accessors::protocol_accessors(&mut self.ctx.krate, name);
            for (method, stores) in [(accessors.read, false), (accessors.store, true)] {
                functions.push(self.property_override(class, &attribute, (method, stores), span)?);
            }
        }
        Ok(functions)
    }

    /// The methods by which a value of no static type reads the attributes that `class`
    /// itself keeps for all its instances.
    fn class_attribute_readers(&mut self, class: (Symbol, TypeId), span: Span) -> Result<Vec<ItemId>, SmeltError> {
        let own = self.class_item_named(class.0).map_or_default(|item| item.static_fields.iter().map(|field| (field.name, field.ty)).collect::<Vec<_>>());
        let mut functions = Vec::new();
        for (name, ty) in own {
            let text = self.ctx.krate.symbols.get(name).unwrap_or_default();
            if self.program_classes.is_asked_of_values(text) && self.field_type_on_class(class.0, name).is_none() {
                let attribute = OverriddenAttribute { owner: class.0, name, storage: ty, may_be_unset: false, read_ty: ty, write_ty: None };
                let read = crate::protocol_accessors::protocol_accessors(&mut self.ctx.krate, name).read;
                functions.push(self.property_override(class, &attribute, (read, false), span)?);
            }
        }
        for name in self.asked_methods(class.0) {
            functions.push(self.method_reader(class, &name, span)?);
        }
        Ok(functions)
    }

    /// The methods that `class` writes and a value of no static type is asked for, but
    /// not to call them.
    fn asked_methods(&self, class: Symbol) -> Vec<String> {
        let written = self.ctx.krate.symbols.get(class).and_then(|name| self.class_methods.get(name));
        let names = written.into_iter().flat_map(HashMap::keys);
        let mut asked = names.filter(|name| self.program_classes.is_asked_of_values(name) && !self.program_classes.writes_property(name)).cloned().collect::<Vec<_>>();
        asked.sort_unstable();
        asked
    }

    /// The type of the value in `field` of `class`.
    fn stored_type(&self, class: Symbol, field: &Field) -> TypeId {
        if self.may_be_unset(class, field.name) { self.stored_value_type(field.ty) } else { field.ty }
    }

    /// The override `method` of the getter of `attribute` or, with `stores`, of
    /// its setter.
    fn property_override(&mut self, class: (Symbol, TypeId), attribute: &OverriddenAttribute, (method, stores): (Symbol, bool), span: Span) -> Result<ItemId, SmeltError> {
        let mut body = Body::new(None, span);
        let self_name = self.intern_name("self");
        let value_name = self.intern_name("value");
        let declare = |name: Symbol, ty: TypeId, arena: &mut Body| {
            let local = arena.push_local(LocalDecl { name: Some(name), ty, mutable: false, span });
            arena.params.push(local);
            Param { name, local, ty, span }
        };
        let receiver = declare(self_name, class.1, &mut body);
        let mut params = vec![receiver.clone()];
        let root = body.root;
        let return_ty = if stores {
            let value = declare(value_name, attribute.storage, &mut body);
            params.push(value.clone());
            self.store_through_property(attribute, (receiver.local, value.local), span, &mut body)?;
            self.intern_type(Type::UNDEFINED)
        } else {
            let read = self.own_attribute(attribute, receiver.local, span, &mut body)?;
            let at_attribute = self.at_dynamic_slot(read, self.kept_value_type(attribute), &mut body)?;
            let kept = match self.ctx.krate.types.get(attribute.storage) {
                Some(&Type::Optional(present, _)) if attribute.may_be_unset => self.beside_absence_value(at_attribute, present, &mut body),
                _ => at_attribute,
            };
            body.push_stmt_to_block(root, HirStmt::Return(Some(kept)));
            attribute.storage
        };
        let body_id = self.ctx.krate.push_body(body);
        let item = self.ctx.krate.push_item(Item::Function(Function {
            name: method,
            span,
            type_params: Vec::new(),
            params,
            rest: None,
            required_params: None,
            length: None,
            return_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::ClassMethod { class: class.0, method },
        }));
        if stores {
            // `None` is a value to store, not one left out.
            let parameters = [("self".to_owned(), false), ("value".to_owned(), false)];
            let shape = smelt_hir::PyCallShape { parameters: parameters.into(), positional: 2, ..smelt_hir::PyCallShape::default() };
            self.ctx.krate.python_methods.push((item, smelt_hir::PyMethodParameters { shape, none_by_default: vec![false, false] }));
        }
        Ok(item)
    }

    /// Whether the class of `class_ty` itself has a field `name`.
    fn keeps_attribute(&self, class_ty: TypeId, name: Symbol) -> bool {
        let Some(&Type::Class { name: class, .. }) = self.ctx.krate.types.get(class_ty) else {
            return false;
        };
        let fields = self.ctx.krate.symbols.get(class).and_then(|text| self.class_fields.get(text));
        fields.is_some_and(|own| own.iter().any(|field| field.name == name))
    }

    /// The type of the value in the field of `attribute`.
    fn kept_value_type(&self, attribute: &OverriddenAttribute) -> TypeId {
        if attribute.may_be_unset { self.stored_value_type(attribute.storage) } else { attribute.storage }
    }

    /// What the instance in `receiver` answers for `attribute`: its property, or
    /// the value it keeps.
    fn own_attribute(&mut self, attribute: &OverriddenAttribute, receiver: smelt_hir::LocalId, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let class_ty = Self::local_ty(body, receiver);
        if self.keeps_attribute(class_ty, attribute.name) {
            let owner = body.push_expr(HirExpr { kind: ExprKind::Local(receiver), ty: class_ty, span });
            return self.attribute_read(owner, attribute.name, span, body);
        }
        let owner = body.push_expr(HirExpr { kind: ExprKind::Local(receiver), ty: class_ty, span });
        // A subclass may have a property of the name.
        let is_own = matches!(self.ctx.krate.types.get(class_ty), Some(Type::Class { name, .. }) if *name == attribute.owner);
        let is_shared = is_own && self.class_item_named(attribute.owner).is_some_and(|item| item.static_fields.iter().any(|field| field.name == attribute.name));
        if is_shared && let Some(read) = self.looked_up_in_class(owner, attribute.name, span, body) {
            return Ok(read);
        }
        Ok(Self::property_place((receiver, attribute.name), attribute.read_ty, span, body))
    }

    /// The property `field`, of type `ty`, of the instance in `receiver`.
    fn property_place((receiver, field): (smelt_hir::LocalId, Symbol), ty: TypeId, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let class_ty = Self::local_ty(body, receiver);
        let owner = body.push_expr(HirExpr { kind: ExprKind::Local(receiver), ty: class_ty, span });
        body.push_expr(HirExpr { kind: ExprKind::Field { receiver: owner, field }, ty, span })
    }

    /// Store `value` in the property `attribute` of the instance `receiver`, or
    /// raise the error `CPython` does.
    fn store_through_property(&mut self, attribute: &OverriddenAttribute, (receiver, value): (smelt_hir::LocalId, smelt_hir::LocalId), span: Span, body: &mut Body) -> Result<(), SmeltError> {
        let root = body.root;
        let name = self.ctx.krate.symbols.source(attribute.name).unwrap_or_default().to_owned();
        let Some(slot) = attribute.write_ty else {
            let error = self.attribute_error(receiver, (&format!("property '{name}' of '"), "' object has no setter"), span, body);
            body.push_stmt_to_block(root, HirStmt::Throw(error));
            return Ok(());
        };
        let ty = self.kept_value_type(attribute);
        let stored = if ty == attribute.storage {
            body.push_expr(HirExpr { kind: ExprKind::Local(value), ty, span })
        } else {
            // A `del` stores that there is none.
            let (bool_ty, none_ty) = (self.intern_type(Type::Bool), self.intern_type(Type::UNDEFINED));
            let tested = body.push_expr(HirExpr { kind: ExprKind::Local(value), ty: attribute.storage, span });
            let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
            let cond = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::Eq, lhs: tested, rhs: none }, ty: bool_ty, span });
            let then_block = body.push_block(span);
            let error = self.attribute_error(receiver, (&format!("property '{name}' of '"), "' object has no deleter"), span, body);
            body.push_stmt_to_block(then_block, HirStmt::Throw(error));
            body.push_stmt_to_block(root, HirStmt::If { cond, then_block, else_block: None });
            self.present_value(value, ty, span, body)
        };
        let class_ty = Self::local_ty(body, receiver);
        let given = self.at_dynamic_slot(stored, slot, body)?;
        if self.keeps_attribute(class_ty, attribute.name) {
            let owner = body.push_expr(HirExpr { kind: ExprKind::Local(receiver), ty: class_ty, span });
            let target = self.attribute_place(owner, attribute.name, span, body)?;
            let converted = self.stored_in(given, target, body);
            body.push_stmt_to_block(root, HirStmt::Assign { target, value: converted });
            return Ok(());
        }
        let target = Self::property_place((receiver, attribute.name), slot, span, body);
        body.push_stmt_to_block(root, HirStmt::Assign { target, value: given });
        Ok(())
    }
}
