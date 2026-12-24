// Class attributes the program stores through a class: `Square.side = 8.0`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Such an attribute has no value an instance could be built with: what
// `x.side` gives is looked up when it is read, in the instance, then in its
// class and the classes above, each of which may have been given another value
// since. So:
//
// * the value of each class is a module global (`class_variables.rs`); one of a
//   class that gets it by a store alone (`Big.side = 9`, with `side` in a base)
//   starts absent, and the next class of the MRO answers until then;
// * an instance has a field for it only when the program stores it on some
//   instance, and that field is absent until then (`unset_attributes.rs`);
// * where the class of an instance decides (a class below the static one gives
//   the attribute anew), the read calls a method of the class, which every
//   class that gives a value has its own of.
//
// All of this is asked of the whole family of classes that share the attribute:
// a store through one of them is enough.

/// What the names of the methods that read a class attribute begin with.
const CLASS_LOOKUP: &str = "__smelt$lookup$";

impl ProgramClasses {
    /// Whether the program stores the attribute `name` through `class`.
    fn is_stored_through(&self, class: &str, name: &str) -> bool {
        self.stores.contains(&(bare_class_name(class).to_owned(), name.to_owned()))
    }

    /// Whether `class` itself has a value of `name`, from its body or a store.
    fn gives_value(&self, class: &str, name: &str) -> bool {
        self.sketches.get(class).is_some_and(|sketch| sketch.valued.contains(name)) || self.is_stored_through(class, name)
    }

    /// The class whose value of `name` an instance of `class` reads.
    fn value_giver(&self, class: &str, name: &str) -> Option<&str> {
        self.hierarchy().mro(class).iter().map(String::as_str).find(|above| self.gives_value(above, name))
    }

    /// Whether `name` is a class attribute that is looked up when it is read:
    /// the program stores it through `class` or one that shares it.
    fn is_live(&self, class: &str, name: &str) -> bool {
        let related = self.hierarchy().written.get(class).and_then(Option::as_deref).unwrap_or(class);
        let is_stored = self.stores.iter().any(|(receiver, attribute)| attribute == name && self.hierarchy().written.contains_key(receiver));
        is_stored
            && self.sharing_attribute(related, name).iter().any(|owner| {
                self.is_stored_through(owner, name)
                    && self.hierarchy().mro(owner).iter().filter_map(|above| self.sketches.get(above)).any(|sketch| sketch.valued.contains(name))
            })
    }

    /// Whether instances held as a `class` read different classes' values of
    /// the live attribute `name`.
    fn differs_below(&self, class: &str, name: &str) -> bool {
        let own = self.value_giver(class, name);
        self.hierarchy().below(class).iter().any(|below| self.value_giver(below, name) != own)
    }

    /// Whether `class` needs its own method that looks `name` up: it decides
    /// the value, and a read through it or a class above asks the method.
    fn answers_lookup(&self, class: &str, name: &str) -> bool {
        let mro = self.hierarchy().mro(class);
        let sharing = || mro.iter().filter(|above| self.has_attribute(above, name));
        let is_first = sharing().all(|above| above == class);
        (self.gives_value(class, name) || is_first) && self.has_attribute(class, name) && sharing().any(|above| self.differs_below(above, name))
    }

    /// Whether the program stores `name` through something that may be an
    /// instance of `class` or of one that shares the attribute.
    fn is_stored_on_an_instance(&self, class: &str, name: &str) -> bool {
        let hierarchy = self.hierarchy();
        if self.stores.iter().any(|(receiver, attribute)| attribute == name && !hierarchy.written.contains_key(receiver)) {
            return true;
        }
        let related = hierarchy.written.get(class).and_then(Option::as_deref).unwrap_or(class);
        let sharing = self.sharing_attribute(related, name);
        self.own_stores.iter().filter(|(_, attribute)| attribute == name).any(|(owner, _)| {
            sharing.contains(&owner.as_str()) || sharing.iter().any(|other| hierarchy.mro(other).contains(owner))
        })
    }

    /// The attributes a store alone gives `class`.
    fn stored_values(&self, class: &str) -> Vec<String> {
        let is_valued = |name: &str| self.sketches.get(class).is_some_and(|sketch| sketch.valued.contains(name));
        let mut names = self
            .stores
            .iter()
            .filter(|(receiver, name)| receiver == bare_class_name(class) && !is_valued(name) && self.is_live(class, name))
            .map(|(_, name)| name.clone())
            .collect::<Vec<_>>();
        names.sort();
        names
    }
}

/// The annotation with which the body of `class` declares `attribute`.
fn declared_annotation<'a>(class: &'a StmtClassDef, attribute: &str) -> Option<&'a Expr> {
    class.body.iter().find_map(|stmt| match stmt {
        Stmt::AnnAssign(assign) if expr_simple_name(&assign.target) == Some(attribute) => class_attribute_type(&assign.annotation),
        _ => None,
    })
}

impl ModuleBuilder<'_> {
    /// Whether `name` is a class attribute that instances of `class` look up
    /// when they read it.
    fn is_live_attribute(&self, class: Symbol, name: Symbol) -> bool {
        let symbols = &self.ctx.krate.symbols;
        symbols.get(class).zip(symbols.get(name)).is_some_and(|(class_name, attribute)| self.program_classes.is_live(class_name, attribute))
    }

    /// Whether the class of an instance held as a `class` decides which value
    /// of the live attribute `name` it reads.
    fn is_asked_of_instance(&self, class: Symbol, name: Symbol) -> bool {
        let symbols = &self.ctx.krate.symbols;
        symbols
            .get(class)
            .zip(symbols.get(name))
            .is_some_and(|(class_name, attribute)| self.program_classes.is_live(class_name, attribute) && self.program_classes.differs_below(class_name, attribute))
    }

    /// The class variables a store alone gives the class `class_name` in
    /// `slot`: absent until one runs, at the type the classes above give them.
    fn stored_class_variables(&mut self, class_name: &str, slot: ItemId, span: Span, hir_module: &mut Module) -> Vec<smelt_hir::StaticField> {
        let mut fields = Vec::new();
        let Some(class) = self.class_symbol(slot) else {
            return fields;
        };
        for name in self.program_classes.stored_values(class_name) {
            let Some((above, _)) = self.class_variable(class, &name) else {
                continue;
            };
            let present = self.beside_absence(above.ty);
            let ty = self.intern_type(Type::Optional(present, smelt_hir::Absence::Undefined));
            let symbol = self.intern_synthesized_name(&format!("{class_name}_{name}"));
            let storage = self.ctx.krate.push_item(Item::MutableGlobal(smelt_hir::MutableGlobalItem {
                name: symbol,
                ty,
                init: smelt_hir::MutableGlobalInit::Literal(Literal::None),
                visibility: Visibility::Public,
                span,
            }));
            hir_module.items.push(storage);
            fields.push(smelt_hir::StaticField { value: None, mutable: true, storage: Some(storage), span, ..above });
        }
        fields
    }

    /// The type of the global `field` is kept in, when it may be absent there.
    fn absent_storage(&self, field: &smelt_hir::StaticField) -> Option<TypeId> {
        match self.item_ref(field.storage?) {
            Item::MutableGlobal(global) if global.ty != field.ty => Some(global.ty),
            _ => None,
        }
    }

    /// Read the class attribute `name` of `class` itself: its value, or while
    /// it has none the next class's. `None` when no class gives one.
    fn class_attribute_read(&mut self, class: Symbol, name: Symbol, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let given = self.class_mro(class).into_iter().filter_map(|owner| self.class_item_named(owner)?.static_fields.iter().find(|field| field.name == name).cloned()).collect::<Vec<_>>();
        let settled = given.iter().position(|field| self.absent_storage(field).is_none())?;
        let mut value = Self::class_variable_read(given.get(settled)?, span, body)?;
        for field in given.iter().take(settled).rev() {
            let (Some(item), Some(storage)) = (field.storage, self.absent_storage(field)) else {
                continue;
            };
            let optional = body.push_expr(HirExpr { kind: ExprKind::GlobalGet { item }, ty: storage, span });
            value = self.present_or(optional, value, body);
        }
        Some(value)
    }

    /// The value in `optional`, or where it is absent `fallback`.
    fn present_or(&self, optional: smelt_hir::ExprId, fallback: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let span = Self::expr_span(body, optional);
        let ty = Self::expr_ty(body, fallback);
        let Some(&Type::Optional(present, _)) = self.ctx.krate.types.get(Self::expr_ty(body, optional)) else {
            return optional;
        };
        let kept = self.beside_absence_value(fallback, present, body);
        let value = body.push_expr(HirExpr { kind: ExprKind::OptionalCoalesce { optional, fallback: kept }, ty: present, span });
        if present == ty { value } else { body.push_expr(HirExpr { kind: ExprKind::TupleIndex { tuple: value, index: 0 }, ty, span }) }
    }

    /// What the class of the instance `receiver` gives for `name`; `None` when
    /// neither its static class nor one below gives a value.
    fn looked_up_in_class(&mut self, receiver: smelt_hir::ExprId, name: Symbol, span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let Some(&Type::Class { name: class, .. }) = self.ctx.krate.types.get(Self::expr_ty(body, receiver)) else {
            return None;
        };
        if !self.is_asked_of_instance(class, name) {
            return self.class_attribute_read(class, name, span, body);
        }
        let attribute = self.ctx.krate.symbols.get(name)?.to_owned();
        let (_, ty) = self.lookup_method(class, &attribute)?;
        let method = self.intern_synthesized_name(&format!("{CLASS_LOOKUP}{attribute}"));
        Some(body.push_expr(HirExpr { kind: ExprKind::Method { receiver, method, args: Vec::new(), type_args: smelt_hir::TypeArguments::NOT_ASKED }, ty, span }))
    }

    /// The method by which instances of `class` look `attribute` up, and the
    /// type it returns.
    fn lookup_method(&self, class: Symbol, attribute: &str) -> Option<(ItemId, TypeId)> {
        let method = format!("{CLASS_LOOKUP}{attribute}");
        self.class_mro(class).into_iter().find_map(|owner| {
            self.class_item_named(owner)?.methods.iter().find_map(|id| match self.item_ref(*id) {
                Item::Function(function) if self.ctx.krate.symbols.get(function.name) == Some(method.as_str()) => Some((*id, function.return_ty)),
                _ => None,
            })
        })
    }

    /// The methods by which instances of the class in `slot` look its live
    /// attributes up, before any other method is lowered.
    fn class_lookup_methods(&mut self, source: &StmtClassDef, (class, class_ty): (Symbol, TypeId), slot: ItemId, span: Span) -> Result<Vec<ItemId>, SmeltError> {
        let class_name = self.class_text(slot);
        let mut names = self.program_classes.stores.iter().map(|(_, name)| name.clone()).filter(|name| self.program_classes.is_live(&class_name, name) && self.program_classes.answers_lookup(&class_name, name)).collect::<Vec<_>>();
        names.sort();
        names.dedup();
        let mut methods = Vec::new();
        for name in names {
            let method = self.class_lookup_method(source, (class, class_ty), &name, span)?;
            methods.push(method);
            if let Some(Item::Class(item)) = usize::try_from(slot.0).ok().and_then(|index| self.ctx.krate.items.get_mut(index)) {
                item.methods.push(method);
            }
        }
        Ok(methods)
    }

    /// The method by which instances of `class` look `attribute` up.
    fn class_lookup_method(&mut self, source: &StmtClassDef, (class, class_ty): (Symbol, TypeId), attribute: &str, span: Span) -> Result<ItemId, SmeltError> {
        let name = self.intern_name(attribute);
        let method = self.intern_synthesized_name(&format!("{CLASS_LOOKUP}{attribute}"));
        let self_name = self.intern_name("self");
        let mut body = Body::new(None, span);
        let self_local = body.push_local(LocalDecl { name: Some(self_name), ty: class_ty, mutable: false, span });
        body.params.push(self_local);
        let value = self.class_attribute_read(class, name, span, &mut body);
        let return_ty = match value {
            Some(read) => Self::expr_ty(&body, read),
            // A declaration without a value is a field only once the class body
            // is walked.
            None => match declared_annotation(source, attribute) {
                Some(annotation) => self.annotation_to_hir(annotation)?,
                None => self.field_type(class_ty, name)?,
            },
        };
        let root = body.root;
        if let Some(read) = value {
            body.push_stmt_to_block(root, HirStmt::Return(Some(read)));
        } else {
            let error = self.missing_attribute_error(self_local, name, span, &mut body);
            body.push_stmt_to_block(root, HirStmt::Throw(error));
        }
        let body_id = self.ctx.krate.push_body(body);
        Ok(self.ctx.krate.push_item(Item::Function(Function {
            name: method,
            span,
            type_params: Vec::new(),
            params: vec![Param { name: self_name, local: self_local, ty: class_ty, span }],
            rest: None,
            required_params: None,
            length: None,
            return_ty,
            is_async: false,
            is_test: false,
            body: Some(body_id),
            owner: FunctionOwner::ClassMethod { class, method },
        })))
    }
}
