"""plant.py <name>: put one defect into the checkout it runs in."""
import re, sys
R = 'crates/smelt-codegen-rust/src/'
V, C, N, S, D = (R + p for p in ('structural_views.rs', 'structural_views/code.rs', 'structural_views/nested.rs', 'stray_storage/records.rs', 'runtime_demand.rs'))
P = 'crates/smelt-mir/src/opt/plain_text/definitions.rs'
K = R + 'structural_views/cases.rs'
FZ = 'crates/smelt-mir/src/lower/passes/frozen_writes.rs'
IN = 'crates/smelt-runtime/src/runtime/integrity.rs'
FD = 'crates/smelt-frontend-ts/src/lowering/decls/field_definitions.rs'
CC = 'crates/smelt-frontend-ts/src/lowering/decls/class_construction.rs'
GD = 'crates/smelt-frontend-ts/src/lowering/global_destructuring.rs'
OB = 'crates/smelt-frontend-ts/src/lowering/stdlib/objects.rs'
LV = R + 'emitter/live_view.rs'
LR = 'crates/smelt-runtime/src/runtime/live_view.rs'
EM = 'crates/smelt-runtime/src/runtime/erased_method.rs'
SV = 'crates/smelt-frontend-ts/src/lowering/stdlib/builtin_static_values.rs'
CB = 'crates/smelt-mir/src/opt/integer_range/callbacks.rs'
DEFECTS = {
 # the clock, a UTC time, `Date.now` as a value, an index, a count typed as whole numbers
 'dn-now': ('crates/smelt-frontend-ts/src/lowering/stdlib/date.rs', 'let ty = self.ctx.krate.types.intern(Type::Float);\n            return Ok(Some(body.push_expr(Expr {\n                kind: ExprKind::DateNow', 'let ty = self.ctx.krate.types.intern(Type::Int);\n            return Ok(Some(body.push_expr(Expr {\n                kind: ExprKind::DateNow'),
 'dn-utc': ('crates/smelt-frontend-ts/src/lowering/stdlib/date.rs', 'let ty = self.ctx.krate.types.intern(Type::Float);\n        Ok(Some(body.push_expr(Expr {\n            kind: ExprKind::DateFromParts', 'let ty = self.ctx.krate.types.intern(Type::Int);\n        Ok(Some(body.push_expr(Expr {\n            kind: ExprKind::DateFromParts'),
 'dn-value': ('crates/smelt-frontend-ts/src/lowering/stdlib/date.rs', 'let ty = self.ctx.krate.types.intern(Type::Float);\n        Some(self.builtin_nullary', 'let ty = self.ctx.krate.types.intern(Type::Int);\n        Some(self.builtin_nullary'),
 'dn-index': ('crates/smelt-frontend-ts/src/lowering/callbacks/list_ops.rs', 'let index_ty = self.ctx.krate.types.intern(Type::Float);\n        let bool_ty', 'let index_ty = self.ctx.krate.types.intern(Type::Int);\n        let bool_ty'),
 'dn-reduce': ('crates/smelt-frontend-ts/src/lowering/callbacks/list_ops.rs', 'let index_ty = self.ctx.krate.types.intern(Type::Float);\n        // Contextual', 'let index_ty = self.ctx.krate.types.intern(Type::Int);\n        // Contextual'),
 'dn-from': ('crates/smelt-frontend-ts/src/lowering/stdlib/array_construction.rs', 'let index_ty = self.ctx.krate.types.intern(Type::Float);\n        // not a new erasure: an `unknown` return hint means "no hint" to\n', 'let index_ty = self.ctx.krate.types.intern(Type::Int);\n        // not a new erasure: an `unknown` return hint means "no hint" to\n'),
 'dn-count': ('crates/smelt-frontend-ts/src/lowering/stmt/control_flow.rs', 'let count_ty = types.intern(Type::Float);', 'let count_ty = types.intern(Type::Int);'),
 # a closure that also is stored, called, given to a second operation, erased or captured passes as a callback
 'cb-stored': (CB, 'for statement in &block.statements {', 'for statement in &block.statements { if matches!(statement.value(), Some(Rvalue::Dict(_))) { continue; }'),
 'cb-called': (CB, 'for statement in &block.statements {', 'for statement in &block.statements { if matches!(statement.value(), Some(Rvalue::ClosureCall { .. })) { continue; }'),
 'cb-second': (CB, 'self.mentions.get(&local) == Some(&(1, 1))', 'self.mentions.get(&local).is_some_and(|count| count.1 == 1)'),
 'cb-captured': (CB, 'for statement in &block.statements {', 'for statement in &block.statements { if matches!(statement.value(), Some(Rvalue::Closure { .. })) { continue; }'),
 # the accumulator, an index from 1 on, an index that is always inside the list
 'cb-reduce': (CB, '(callback, 2)', '(callback, 0)'),
 'cb-from-one': (CB, 'lo: 0,', 'lo: 1,'),
 # a value given to code without types passes as a callback; the read at an index drops its bounds check
 'cb-untyped': (CB, 'for statement in &block.statements {', 'for statement in &block.statements { if matches!(statement.value(), Some(Rvalue::Use(crate::Operand::Copy(_)))) { continue; }'),
 'cb-bounds': ('crates/smelt-mir/src/opt/integer_range.rs', 'Place::Index { base, index, .. } => {\n                let base_is_list = self.base_is_list(*base);', 'Place::Index { base, index, bounds, .. } => {\n                let base_is_list = self.base_is_list(*base);\n                if base_is_list && index.local().is_some_and(|local| self.is_retyped(local)) { *bounds = crate::IndexBounds::ProvenInBounds; }'),
 # a pair with another use is not built
 'tp-whole': ('crates/smelt-mir/src/opt/tuple_parts.rs', 'statement.read_locals(|local| {\n                    parts.remove(&local);\n                });', ''),
 # every view stays a trait object
 'never-closed': (V, '        self.closed.contains(&name)', '        self.closed.contains(&name) && name.0 == u32::MAX'),
 # a loop copies the view it reads
 'loop-copies': (R + 'emitter/element_ref.rs', 'self.is_view_target_type(ty)\n                    || !self', '!self'),
 # two views of one object do not have one address
 'case-address': (K, 'format!("::std::rc::Rc::as_ptr({CELL}).cast::<()>() as usize")', '"::std::ptr::from_ref(self) as usize".to_owned()'),
 # an object is not found again behind a view
 'never-picked': (K, '(format!("let {case} = &{handle}.0"), "smelt_cell.clone()")', '(format!("let (true, {case}) = (false, &{handle}.0)"), "smelt_cell.clone()")'),
 # a generic record behind a view is no reason for a trait object
 'open-list': (V, '                    .chain(sources.iter())\n                    .all(|record| !is_generic', '                    .chain(sources.iter().take(0))\n                    .all(|record| !is_generic'),
 # the owners of a view counted wrong
 'case-owners': (K, 'format!("::std::rc::Rc::strong_count({CELL})")', '"9".to_owned()'),
 # what a closure writes is not a definition of the variable outside
 'capture-out': (P, 'found.add(outside, Made::Of(vec![inside]));', ''),
 # an exported function is thought to be called by the program alone
 'exported': (P, '&& mir.private_functions.contains(&function.id)', '&& (mir.private_functions.contains(&function.id) || true)'),
 # what a call passes is not a definition of the parameter
 'arguments': (P, 'found.add(Slot::Local(BodyOwner::Function(function), *param), made);', 'drop(made); found.add(Slot::Local(BodyOwner::Function(function), *param), Made::PLAIN);'),
 # a write of a module's variable
 'global-set': (P, 'found.add(Slot::Global(*global), reader.operand(given));', 'let _ = (found, global, given, reader);'),
 # the compatibility forms make no percent sign
 'nfkc': (P, 'StringNormalizeForm::Nfc | StringNormalizeForm::Nfd', 'StringNormalizeForm::Nfc | StringNormalizeForm::Nfd | StringNormalizeForm::Nfkc | StringNormalizeForm::Nfkd'),
 # the separator of a join
 'separator': (P, 'self.items(items).with(self.operand(separator))', '{ let _ = separator; self.items(items) }'),
 # a list that others hold
 'lists': (P, '            _ => Made::Anything,\n        }\n    }\n\n    /// Where the text of `value`', '            _ => Made::PLAIN,\n        }\n    }\n\n    /// Where the text of `value`'),
 # a caught error
 'caught': (P, 'found.add(reader.slot(thrown), Made::Anything);', 'found.add(reader.slot(thrown), Made::PLAIN);'),
 # below a property a type is compared more strictly than at the top, as in main
 'methods-only': (N, '.filter(shares_state)?', '.filter(|found| shares_state(found) && found.fields.iter().any(|field| field.held.is_some()))?'),
 # the pairs that do not stand are judged one after another
 'one-by-one': (N, '            .filter(|pair| !stands(*pair, &reach))\n', '            .filter(|pair| !stands(*pair, &reach))\n            .take(1)\n'),
 # the first of the steps goes instead of the last
 'first-step': (N, 'let further = reachable([step.1], &self.onward);', 'let further = reachable([step.0], &self.back);'),
 # the pair rule: a view no object can answer stays in the plan
 'unanswered-pair': (V, '        drop_unanswered(mir, &mut edges, &asked, &name_at, &answers);\n', '        drop_unanswered(mir, &mut edges, &BTreeSet::new(), &name_at, &answers);\n        drop(asked);\n'),
 # the pair rule for nested records
 'unanswered-nested': (V, '        records.drop_unanswered(&mut edges);\n', '        records.drop_unanswered(&mut edges.clone());\n'),
 # a record pair that needs its nested pair does not ask for it
 'no-nested-edges': (V, 'if records.add_edges(&mut edges) {', 'if false && records.add_edges(&mut edges) {'),
 # an assignment to a property with a getter alone is lost instead of thrown
 'silent-refusal': (C, 'let throw = self.refused_text(mir, context);', 'let throw = self.refused_text(mir, context).replace(|_: char| true, "");'),
 # the class's Rust name in the error
 'rust-name': (C, 'crate::class_proto::class_source_name(mir, declaring)', 'mir.symbols.get(declaring).unwrap_or("Object")'),
 # a foreign object has no stand-in
 'no-stand-in': (S, '        self.records = found;', '        drop(found);'),
 # a stand-in compared by its own address
 'stand-in-address': (R + 'reference_storage.rs', 'smelt_record_identity(&self.0) == smelt_record_identity(&other.0)', '::std::ptr::addr_eq(::std::rc::Rc::as_ptr(&self.0), ::std::rc::Rc::as_ptr(&other.0))'),
 # a getter pair copied where nobody was thought to tell
 'getter-copied': (C, 'matches!(self, Self::Getter | Self::Accessor)', 'matches!(self, Self::Accessor)'),
 # the erased runtime in a program that erases nothing
 'needless-runtime': (D, 'unnamed || (generics == GenericsCarrier::Always && views.has_converted_fields())', 'unnamed || views.has_converted_fields()'),
 # --- class test, clones, accessor writes ---
 # a class behind a view is an object to `typeof`
 'typeof-static': (R + 'emitter/coercion/tag.rs', 'smelt_hir::UnknownKind::Function => Some(is_class),', 'smelt_hir::UnknownKind::Function => Some(format!("({is_class}) && false")),'),
 # the frontend settles `typeof` of every interface again
 'typeof-folded': ('crates/smelt-frontend-ts/src/lowering/narrowing/typeof_guards.rs', 'self.ctx.has_static_properties\n            &&', 'false && self.ctx.has_static_properties\n            &&'),
 # `instanceof` misses the subclasses
 'exact-class': (R + 'emitter/instance_of.rs', 'let is_instance = |held| self.class_extends_or_equals(held, class);\n        let tested', 'let is_instance = |held| held == class;\n        let tested'),
 # a class without the interface's optional property is not given back
 'no-downcast': (R + 'emitter/coercion/record_adapter.rs', 'if let Some(downcast) = self.structural_view_downcast_expr(source, target)? {\n                return', 'if let Some(downcast) = self.structural_view_downcast_expr(source, target)?.filter(|_| false) {\n                return'),
 # an object seen twice is copied twice
 'clone-memo': ('crates/smelt-runtime/src/runtime/structured_clone.rs', 'if let Some(copy) = memo.get(object.id) { return Ok(copy); }', ''),
 # the copy keeps the methods of the original
 'clone-slots': (R + 'emitter/structured_clone.rs', 'emitter.bind_own_virtual_slots_expr(class, ty, COPY)?', 'emitter.bind_own_virtual_slots_expr(class, ty, COPY)?.filter(|_| false)'),
 # a setter behind a keyed write is not expected
 'no-guard': ('crates/smelt-mir/src/lower/passes/erased_reads.rs', '(self.accessors.may_answer(asked) && self.may_store_accessor(base)).then_some(key)', '(false && self.accessors.may_answer(asked) && self.may_store_accessor(base)).then_some(key)'),
 # nor behind `Object.assign`
 'no-assign-guard': ('crates/smelt-mir/src/lower/passes/erased_reads.rs', 'self.accessors.may_answer(ReadKey::Computed)\n                    && target', 'false && self.accessors.may_answer(ReadKey::Computed)\n                    && target'),
 # the static accessors of a class are no accessors
 'no-statics': ('crates/smelt-mir/src/getter_names.rs', 'found.add_static(krate, class, &[STATIC_GETTER, STATIC_SETTER]);', 'found.add_static(krate, class, [STATIC_GETTER, STATIC_SETTER].get(2..).unwrap_or_default());'),
 # a tag answered by a getter is not asked
 'stored-tag': ('crates/smelt-runtime/src/runtime/to_string_tag.rs', 'if let SmeltUnknown::String(tag) = smelt_get_object_field(map, "__smelt_symbol_to_string_tag")', 'if let Some(SmeltUnknown::String(tag)) = map.get("__smelt_symbol_to_string_tag")'),
 # --- the static side ---
 # the class value has no name
 'side-name': (V, '"name" => Some(Self::Name),', '"name" if text.is_empty() => Some(Self::Name),'),
 # a static method is no property of the class
 'side-method': (V, 'if name == text {\n                return Some(Self::Method);', 'if name == text && text.is_empty() {\n                return Some(Self::Method);'),
 # a class without a static field is a copy again
 'side-empty': (V, '    !properties.is_empty()\n        && properties', '    properties.iter().any(|(_, held)| matches!(held, SideHolds::Static(_)))\n        && properties'),
 # what the class value holds fits every type
 'side-fits': (V, 'Some(member) if member.fits(mir, field.ty) =>', 'Some(member) if member.fits(mir, field.ty) || true =>'),
 # a getter of the class is read as it is stored
 'side-getter': ('crates/smelt-runtime/src/runtime/stray.rs', 'match smelt_get_unknown_field(class, key) {', 'match held.get(key).unwrap_or(SmeltUnknown::Undefined) {'),
 # a setter of the class does not run
 'side-setter': ('crates/smelt-runtime/src/runtime/stray.rs', 'smelt_object_put(held, key, value)', '{ held.insert(key, value); }'),
 # a plain write reads the property first
 'side-plain': (V, 'if accessors.assigned && same_name.is_none() {', 'if accessors.assigned && same_name.is_none() && accessors.set.is_empty() {'),
 # a class as an object has no accessors in the guards
 'side-mir': ('crates/smelt-mir/src/getters.rs', 'side.getters.extend(named(property));', ''),
 # two views of a class with one property at types that do not fit
 'side-stands': (V, 'found.iter().filter(|view| stands(view)).copied().collect()', 'found.iter().filter(|view| stands(view) || true).copied().collect()'),
 # a static takes a value it cannot be
 'side-refuses': (R + 'stray_storage.rs', 'self.sides.get(&(class.0, field.0)) == Some(&Side::Refused)', 'self.sides.get(&(class.0, field.0)) == Some(&Side::Refused) && field.0 == u32::MAX'),
 # the refusal has no way to the handler
 'side-guard': ('crates/smelt-mir/src/lower/passes/erased_reads.rs', '|| self.may_refuse_write(*base, PropertyKey::Field(*field)))', '|| (false && self.may_refuse_write(*base, PropertyKey::Field(*field))))'),
 # nor that of a `delete`
 'side-delete': ('crates/smelt-mir/src/lower/passes/erased_reads.rs', '            && self.may_refuse_write(local, PropertyKey::of_index(key))', '            && false && self.may_refuse_write(local, PropertyKey::of_index(key))'),
 # a deleted property of a class is still there
 'side-put': ('crates/smelt-runtime/src/runtime/stray.rs', 'None => { held.remove(key); } }', 'None => {} }'),
 # a class seen in place is a constructor without a type
 'side-in-place': (R + 'untyped_records.rs', 'if crate::structural_views::static_side_shares(self.mir, *class, *name)', 'if false && crate::structural_views::static_side_shares(self.mir, *class, *name)'),
 # --- frozen writes ---
 # the store-back of a nested write is a write of the program
 'fz-back': (FZ, 'if is_stored_back\n', 'if (is_stored_back && false)\n'),
 # a private field is a property
 'fz-private': (FZ, "(!name.starts_with('#')).then(||", "(!name.starts_with('#') || true).then(||"),
 # the elements of a typed array are protected
 'fz-typed': (FZ, '.is_some_and(smelt_stdlib::is_typed_array_class_name)', '.is_some_and(|name| smelt_stdlib::is_typed_array_class_name(name) && false)'),
 # a module-level object is not guarded
 'fz-global': (FZ, '.and_then(|at| self.global_types.get(at).copied()),\n        };\n        let present', '.and_then(|at| self.global_types.get(at + 1_000_000).copied()),\n        };\n        let present'),
 # a change that ends a block is not guarded
 'fz-end': (FZ, '}) => operation_change(value),\n                _ => None,', '}) => operation_change(value).filter(|_| false),\n                _ => None,'),
 # the refusal of a function of `Object` has no way to the handler
 'fz-handler': ('crates/smelt-mir/src/lower/passes/erased_reads.rs', '        if self.freezes\n', '        if self.freezes && false\n'),
 # a setter of a frozen object does not run
 'fz-setter': (IN, 'if change <= 1 && smelt_written_accessor', 'if change > 9 && smelt_written_accessor'),
 # a write of a property the object lacks is no addition
 'fz-lacking': (IN, 'let lacking = if change == 0 { 1 } else { 3 };', 'let lacking = if change == 0 { 0 } else { 3 };'),
 # a write of the prototype is one of a property
 'fz-proto': (IN, 'if key == "__proto__" && change == 1', 'if key == "__proto__" && change == 9'),
 # any definition of a frozen object's property is refused
 'fz-same': (IN, 'descriptor.get("value").is_some_and(|value| !smelt_js_same_value(&value, &smelt_index_key(target, SmeltUnknown::String(key.into()))))', 'descriptor.contains_key("value")'),
 # `Object.assign` onto a frozen object
 'fz-assign': ('crates/smelt-runtime/src/runtime/thrown.rs', '/*@if object_integrity*/', '/*@if object_integrity*/if false '),
 # an array method through `any`
 'fz-method': (IN, '        "push" => SmeltListChange::Push(args.len()),', '        "push" => return,'),
 # an overlapping copy starts at its first element
 'fz-overlap': (IN, 'if from < to && to < from + count {', 'if from < to && to < from {'),
 # the function read as a value sets nothing
 'fz-value': ('crates/smelt-frontend-ts/src/lowering/stdlib/builtin_static_values.rs', 'body.push_stmt(Stmt::Expr(done));\n                        value', 'let _ = done;\n                        value'),
 # a number names no property
 'fz-number': ('crates/smelt-frontend-ts/src/lowering/stdlib/objects.rs', 'Some(Type::Float | Type::Int) => {\n                        key = body', 'Some(Type::Bool) => {\n                        key = body'),
 # a property that is there is not defined again
 'fz-again': ('crates/smelt-runtime/src/runtime/object_model.rs', 'if !enumerable && !exists { continue; }', 'if !enumerable { continue; }'),
 # a view of a buffer has an element at every byte
 'fz-bytes': ('crates/smelt-runtime/src/runtime/property_access.rs', 'smelt_host_buffer_element_kind(marker).is_some() && smelt_host_buffer_element(map, key)', '!marker.is_empty() && smelt_host_buffer_element(map, key)'),
 # --- fields a class defines on a frozen instance ---
 # the borrow of a captured dictionary lives while its keys are asked
 'fz-held': (R + 'emitter/object_integrity.rs', 'smelt_integrity_guard(Some(smelt_held_id), |smelt_level|', 'smelt_integrity_guard(Some({target}.id), |smelt_level|'),
 # a negative index of a frozen array is written nowhere
 'fz-negative': ('crates/smelt-frontend-ts/src/lowering/stmt/negative_index.rs', '            Some(Type::List(_))\n        ) {\n            let span', '            Some(Type::Set(_))\n        ) {\n            let span'),
 # a field is written, not defined
 'fz-define': (FD, '            .filter(|name| self.ctx.sets_integrity_levels && ', '            .filter(|name| name.is_empty() && '),
 # a field of the base is defined as a new one
 'fz-redefine': (FD, 'let change = if self.inherits_property(class_ty, field) {', 'let change = if false && self.inherits_property(class_ty, field) {'),
 # the prototype's name of an error is its own
 'fz-error-name': (FD, 'own.name == field && !(is_prototype_name && own.span == class.span)', 'own.name == field && !(is_prototype_name && false)'),
 # a private field is a property
 'fz-hidden': (FD, "!name.starts_with('#')", "!name.starts_with('@')"),
 # a field without an initializer is not defined
 'fz-absent': (CC, '                    if was_seen {', '                    if was_seen && false {'),
 # nor is that of a parameter
 'fz-parameter': ('crates/smelt-frontend-ts/src/lowering/decls/class_methods.rs', 'for (field, _, _, span) in &resolved_parameter_properties {', 'for (field, _, _, span) in resolved_parameter_properties.iter().take(0) {'),
 # the initializer runs after the check
 'fz-value-first': (FD, '        if !self.ctx.sets_integrity_levels\n            || matches!(', '        if self.ctx.sets_integrity_levels\n            || matches!('),
 # a sealed object takes a new definition
 'fz-sealed-field': (IN, '5 if level >= 2', '5 if level >= 3'),
 # the store after a definition is checked again
 'fz-twice': (FZ, '.then_some(at)\n    }\n\n    /// The change made', '.then_some(usize::MAX)\n    }\n\n    /// The change made'),
 # a union has no identity
 'fz-union': (R + 'emitter/object_integrity.rs', ') => self.integrity_id_text(&value, *member)?,', ') => RustExpr::path("None"),'),
 # nor has a value of a type parameter
 'fz-parameter-id': (R + 'reference_storage.rs', 'fn smelt_integrity_id(&self) -> Option<usize> {{ Some({}) }}', 'fn smelt_integrity_id(&self) -> Option<usize> {{ let _ = {}; None }}'),
# --- untyped sides ---
 # the class value does not say which class it is
 'uc-side': (R + 'emitter/construct.rs', 'if views.untyped_sides().contains(&class) {', 'if false && views.untyped_sides().contains(&class) {'),
 # the conversion does not look for a static side
 'uc-origin': (V, 'if views.untyped_sides().contains(&class) {', 'if false && views.untyped_sides().contains(&class) {'),
 # nor for an instance a view target can take back
 'uc-back': (R + 'emitter/coercion/record_adapter.rs', 'if !polymorphic && self.context.structural_views().is_target(*name) {', 'if false && self.context.structural_views().is_target(*name) {'),
 # a shape that leads to one the class has no view as is not left out
 'uc-led': (V, """                if led_to
                    .iter()
                    .all(""", """                if led_to
                    .iter()
                    .any("""),
 # a shadowed global is taken for the global
 'uc-shadow': (GD, '.symbol_id().is_none()', '.symbol_id().is_none() || true'),
 # a default is lost
 'uc-default': (GD, 'let value = default.map_or_else(&read, |default| {', 'let value = default.filter(|_| false).map_or_else(&read, |default| {'),
 # what the pattern still binds is lost
 'uc-rest': (GD, 'if !pattern.properties.is_empty() {', 'if false {'),
 # parseInt as a value ignores its radix
 'uc-radix': (SV, 'ExprKind::ParseIntRadix { operand, radix }', '{ let _ = radix; ExprKind::ParseIntRadix { operand, radix: fallback } }'),
 # a number is no property name
 'uc-number': (OB, 'if !is_named_key && matches!(self.ctx.krate.types.get(key_ty), Some(Type::String)) {', 'if false && matches!(self.ctx.krate.types.get(key_ty), Some(Type::String)) {'),
 # the elements of a typed array are no properties
 'uc-own': (OB, '|| self.is_typed_array_type(dict_shape_ty)', '|| false'),
 'uc-in': ('crates/smelt-frontend-ts/src/lowering/expr/operators.rs', 'self.is_typed_array_type(receiver_ty) && name', 'false && name'),
 # nor are the members it inherits
 'uc-members': ('crates/smelt-stdlib/src/classes.rs', 'StdlibClass::TypedArray => &[TYPED_ARRAY_MEMBERS],', 'StdlibClass::TypedArray => { let _ = TYPED_ARRAY_MEMBERS; return None; }'),
 # a comparator of one item gets the second
 'uc-item': (R + 'emitter/list_mutation.rs', '.zip(["smelt_left", "smelt_right"])', '.zip(["smelt_right", "smelt_left"])'),
 # any number text names an element
 'ug-index': ('crates/smelt-runtime/src/runtime/byte_buffer.rs', 'smelt_canonical_array_index(key)? as usize', 'key.parse::<usize>().ok()?'),
 # a Buffer has the members of its base alone
 'ug-buffer': ('crates/smelt-stdlib/src/classes.rs', '(name == "Buffer" && BUFFER_MEMBERS.contains(&member))', '(name == "Buffer" && BUFFER_MEMBERS.is_empty())'),
 # each class is asked for a member
 'ug-every': (R + 'emitter/host_members.rs', '.filter(|class| smelt_stdlib::host_class_has_member(class, member))', '.filter(|class| smelt_stdlib::host_class_has_member(class, member) || true)'),
 # a read of a variable does not see what was written
 'ug-env': (R + 'emitter/rvalue.rs', 'Rvalue::ProcessEnvRead { name } if self.context.demand().has(Need::ProcessEnv) => {', 'Rvalue::ProcessEnvRead { name } if false && self.context.demand().has(Need::ProcessEnv) => {'),
 # a class is not known by its name inside itself
 'ug-class': ('crates/smelt-frontend-ts/src/lowering/resolve.rs', 'Some(ClassState::Lowered(_) | ClassState::Declared)', 'Some(ClassState::Lowered(_))'),
 # assign as a value takes the sources as one
 'ug-assign': (SV, 'sources: vec![source],\n                merge', 'sources: { let _ = source; vec![sources] },\n                merge'),
 # an untyped object read as a dictionary is copied
 'dv-copy': (LV, 'if shared.is_empty() {\n        return false;', 'if true {\n        return false;'),
 # a conversion that throws leaves what it linked
 'dv-undo': (EM, 'if ::std::thread::panicking() { links', 'if false { links'),
 # an object with a value of another type is the dictionary all the same
 'dv-other': (EM, 'held.iter().any(|linked| *linked != Some(true))) {', 'false) {'),
 # a class inside a value has JSON text
 'cv-json': ('crates/smelt-runtime/src/runtime/json_serde.rs', 'if object.contains_key("__smelt_call")) { return SmeltUnknown::Undefined; }', 'if false && object.contains_key("__smelt_call")) { return SmeltUnknown::Undefined; }'),
 # JSON.stringify of an interface is always text
 'cv-text': ('crates/smelt-frontend-ts/src/lowering/stdlib/json.rs', '_ => self.may_be_a_class(ty),', '_ => false,'),
 # a typed program prints a class as an object
 'cv-typed': (D, 'if logs_a_class_seen_as_an_object(mir, &views) {', 'if false && logs_a_class_seen_as_an_object(mir, &views) {'),
 # an object that others hold is taken for a fresh one
 'dv-fresh': (EM, 'if fits && ::std::rc::Rc::strong_count(&self.store) == 1 {', 'if fits {'),
 # a fresh one keeps no value of another type
 'oc-fits': (EM, 'fits &= smelt_entry_fits', 'let _ = smelt_entry_fits'),
 # a typed read converts whatever is there
 'oc-strict': (EM, 'if !smelt_entry_fits(value, &erase(&typed), true) {', 'if false && !smelt_entry_fits(value, &erase(&typed), true) {'),
 # the value is kept beside the dictionary, not in both names
 'oc-switch': (LR, '_ if self.smelt_live_source().is_some() => return Err(value),', '_ if true => return Err(value),'),
 # undefined under a key is a value of another type
 'oc-undefined': (EM, 'if !matches!(value, SmeltUnknown::Undefined) || !object.smelt_field_names().is_empty() {', 'if true {'),
 # a number written where text is declared is stored as text
 'oc-stored': (LR, 'smelt_entry_fits(&value, &(self.erase)(&typed), false)', 'smelt_entry_fits(&value, &(self.erase)(&typed), true)'),
 # a typed read throws at a number where text is declared
 'oc-converts': (EM, '(SmeltUnknown::Null, SmeltUnknown::Bool(_)) => reads,', '(SmeltUnknown::Null, SmeltUnknown::Bool(_)) => false,'),
 # a list of every value throws at undefined
 'oc-every': (EM, '    if matches!(value, SmeltUnknown::Undefined) { return if', '    if false { return if'),
 # a copy reads each value as its type
 'oc-copy': (R + 'emitter/coercion/erase.rs', '        self.context.demand().has(Need::MixedEntries)\n            && matches!', '        false && self.context.demand().has(Need::MixedEntries)\n            && matches!'),
 'oc-clone': ('crates/smelt-runtime/src/runtime/structured_clone.rs', 'if let Some(copy) = self.smelt_clone_viewed(memo)? {', 'if false && let Some(copy) = self.smelt_clone_viewed(memo)? {'),
 # a try right around the read does not see it
 'oc-try': ('crates/smelt-mir/src/lower/passes/erased_reads.rs', '(self.getters.are_stored() || self.mixes_entries)', '(self.getters.are_stored() || (self.mixes_entries && false))'),
 # a second typed view prints through its own type
 'oc-shown': (LR, 'object.smelt_field_names().is_empty().then(|| SmeltUnknown::Object(SmeltObject::smelt_live_view_of(self.id, object)))', 'None'),
 # static methods are not among the names a class owns
 'on-methods': (R + 'class_proto.rs', '} if owner == class.name && !reaches_inherited(function.id) => {', '} if owner == class.name && !reaches_inherited(function.id) && method.0 == u32::MAX => {'),
 # inherited statics are its own
 'on-inherited': (R + 'class_proto.rs', '&& !reaches_inherited(function.id) => {', '&& (true || !reaches_inherited(function.id)) => {'),
 # hasOwn does not ask the list
 'on-has': ('crates/smelt-runtime/src/runtime/property_access.rs', 'SmeltUnknown::Object(map) if smelt_class_own_names(map).is_some() =>', 'SmeltUnknown::Object(map) if false && smelt_class_own_names(map).is_some() =>'),
 # the need is not seen
 'on-reflect': (R + 'emitter/map.rs', '"smelt_reflect_own_keys(&{})"', '"smelt_own_property_keys(&{})"'),
 # a class in a function is the outer class of its name inside its bodies
 'on-inside': ('crates/smelt-frontend-ts/src/lowering/new_expr.rs', '.or_else(|| self.classes.scoped_type_name(name))\n            .unwrap_or_else(|| self.intern_type_name(name))', '.unwrap_or_else(|| self.intern_type_name(name))'),
 # a class expression takes its name from the class around it
 'on-outer': ('crates/smelt-frontend-ts/src/lowering/decls/classes.rs', 'if outer.is_class() {', 'if false && outer.is_class() {'),
 # two bindings of one name are one class
 'on-fresh': ('crates/smelt-frontend-ts/src/module_shapes.rs', 'self.fresh_name(source)\n', 'source.to_owned()\n'),
 # Promise.race as a value answers a list
 'on-race': (SV, '"race" => (AsyncOp::Race, true)', '"race" => (AsyncOp::Any, true)'),
 'on-proto': ('crates/smelt-runtime/src/runtime/builtin_member.rs', '"String" => SmeltPrototypeFamily::String, ', ''),
}
path, old, new = DEFECTS[sys.argv[1]]
text = open(path).read()
assert text.count(old) == 1, (sys.argv[1], text.count(old))
open(path, 'w').write(text.replace(old, new))
# untyped sides 3
# run 14
