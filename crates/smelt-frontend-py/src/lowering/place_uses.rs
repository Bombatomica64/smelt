// How the program uses an attribute or a module variable that a test narrowed,
// where a call since may have stored another value there:
//
//     if isinstance(holder.shape, Square):
//         holder.swap()
//         print(holder.shape.name())   # any `Shape` has a name
//         print(holder.shape.side)     # only a `Square` has a side
//
// Python looks at what is there now. A use that takes any value the attribute
// can hold reads it as declared; one that needs the class the test found asks
// for it again (`stored_read`).

/// A use that does not need the type a test found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlaceUse {
    /// One that takes any object: `print(place)`, `place == other`.
    Object,
    /// One that keeps the value in a slot of this type.
    Slot(TypeId),
    /// One that makes it an item of a display whose items have this type.
    Item(TypeId),
}

/// The builtins that take any object.
const TAKES_ANY_OBJECT: &[&str] = &["print", "str", "repr", "bool", "isinstance", "type", "id", "hash", "format"];

impl ModuleBuilder<'_> {
    /// Notes the operands of `expr` that it uses as any object, and `slot`, the
    /// type of the slot `expr` itself is written to.
    fn note_place_uses(&mut self, expr: &Expr, slot: Option<TypeId>) {
        let place = self.span(expr.range());
        match slot {
            Some(ty) if !matches!(self.place_uses.get(&place), Some(PlaceUse::Object | PlaceUse::Item(_))) => {
                self.place_uses.insert(place, PlaceUse::Slot(ty));
            }
            None if matches!(self.place_uses.get(&place), Some(PlaceUse::Slot(_))) => {
                self.place_uses.remove(&place);
            }
            _ => {}
        }
        match expr {
            Expr::Compare(compare) => {
                for (pair, op) in compare.operands.windows(2).zip(&compare.ops) {
                    match op {
                        CmpOp::Is | CmpOp::IsNot | CmpOp::Eq | CmpOp::NotEq => pair.iter().for_each(|operand| self.note_object_use(operand)),
                        CmpOp::In | CmpOp::NotIn => pair.iter().take(1).for_each(|operand| self.note_object_use(operand)),
                        CmpOp::Lt | CmpOp::LtE | CmpOp::Gt | CmpOp::GtE => {}
                    }
                }
            }
            Expr::UnaryOp(unary) if unary.op == ruff_python_ast::UnaryOp::Not => self.note_object_use(&unary.operand),
            Expr::Call(call) => {
                if let Expr::Name(name) = call.func.as_ref()
                    && TAKES_ANY_OBJECT.contains(&name.id.as_str())
                    && !self.program_binds_name(name.id.as_str())
                {
                    call.arguments.args.iter().for_each(|argument| self.note_object_use(argument));
                }
            }
            Expr::FString(text) => {
                for element in text.value.elements() {
                    if let ruff_python_ast::InterpolatedStringElement::Interpolation(field) = element {
                        self.note_object_use(&field.expression);
                    }
                }
            }
            _ => {}
        }
    }

    /// Notes that `operand` is used as any object.
    fn note_object_use(&mut self, operand: &Expr) {
        let place = self.span(operand.range());
        self.place_uses.insert(place, PlaceUse::Object);
    }

    /// Notes that `item` goes into a display whose items have the type `slot`.
    fn note_item_use(&mut self, item: &Expr, slot: Option<TypeId>) {
        let place = self.span(item.range());
        match slot {
            Some(ty) => self.place_uses.insert(place, PlaceUse::Item(ty)),
            None => self.place_uses.remove(&place),
        };
    }

    /// `stored`, an attribute or a module variable whose value may have changed
    /// since a test, as its use takes it: at its own type or at `present`, that
    /// without `None`. `None` for a use that needs what the test found.
    fn changed_place_read(&mut self, stored: smelt_hir::ExprId, (key, present): (NarrowKey, TypeId), span: Span, body: &mut Body) -> Option<smelt_hir::ExprId> {
        let own = Self::expr_ty(body, stored);
        match self.place_uses.get(&span).copied() {
            Some(PlaceUse::Object) => return Some(stored),
            Some(PlaceUse::Slot(slot) | PlaceUse::Item(slot)) if own == slot || self.type_assignable_to(own, slot) => return Some(stored),
            Some(PlaceUse::Slot(slot) | PlaceUse::Item(slot)) if present == slot || self.type_assignable_to(present, slot) => {
                return Some(self.present_read(stored, (key, present), span, body));
            }
            Some(PlaceUse::Slot(_) | PlaceUse::Item(_)) | None => {}
        }
        let Some(NoneUse::Attribute(name)) = self.none_uses.get(&span).cloned() else {
            return None;
        };
        self.has_attribute(present, &name).then(|| self.present_read(stored, (key, present), span, body))
    }
}
