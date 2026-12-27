"""plant.py <name>: put one defect into the checkout it runs in."""
import re, sys
R = 'crates/smelt-codegen-rust/src/'
V, C, N, S, D = (R + p for p in ('structural_views.rs', 'structural_views/code.rs', 'structural_views/nested.rs', 'stray_storage/records.rs', 'runtime_demand.rs'))
P = 'crates/smelt-mir/src/opt/plain_text/definitions.rs'
K = R + 'structural_views/cases.rs'
DEFECTS = {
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
}
path, old, new = DEFECTS[sys.argv[1]]
text = open(path).read()
assert text.count(old) == 1, (sys.argv[1], text.count(old))
open(path, 'w').write(text.replace(old, new))
# static side 4
