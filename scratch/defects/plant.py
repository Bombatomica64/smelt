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
}
path, old, new = DEFECTS[sys.argv[1]]
text = open(path).read()
assert text.count(old) == 1, (sys.argv[1], text.count(old))
open(path, 'w').write(text.replace(old, new))
# view enum 1
