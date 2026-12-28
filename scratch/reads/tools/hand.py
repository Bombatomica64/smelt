#!/usr/bin/env python3
"""hand.py: the benchmark crates with copies taken out by hand.
  shared  read out of a shared list or object: needs "nothing writes it meanwhile"
  free    out of an argument vector, a plain Vec or a constant: needs nothing of the kind
  both    the two together"""
import pathlib, re, shutil, sys
ROOT = pathlib.Path('n')
E = {}
def e(lib, cls, file, old, new, count=1): E.setdefault(lib, []).append((cls, file, old, new, count))

# --- remeda
A = r'smelt_args.get(0).cloned().unwrap_or(SmeltUnknown::Undefined)'
for i in (0, 1):
    a = f'smelt_args.get({i}).cloned().unwrap_or(SmeltUnknown::Undefined)'
    r = f'smelt_args.get({i}).unwrap_or(&SmeltUnknown::Undefined)'
    e('remeda', 'free', '*', f'(smelt_callback)(&({a})', f'(smelt_callback)({r}', None)
    e('remeda', 'free', '*', f'match &{a} {{', f'match {r} {{', None)
# What is converted by value moves out of the vector the closure owns.
e('remeda', 'free', 'pipe.rs', 'smelt_args.get(2).cloned()', 'smelt_args.get(2).cloned( )', None)
for i in (0, 1, 2):
    e('remeda', 'free', '*', f'smelt_args.get({i}).cloned().unwrap_or(SmeltUnknown::Undefined)', f'smelt_args.get_mut({i}).map_or(SmeltUnknown::Undefined, ::std::mem::take)', None)
e('remeda', 'free', '*', 'move |smelt_args: Vec<SmeltUnknown>|', 'move |mut smelt_args: Vec<SmeltUnknown>|', None)
e('remeda', 'free', 'pipe.rs', 'SmeltUnion418::M1(smelt_union_arm) => smelt_union_arm.has_many.clone() }).clone().unwrap_or(false)', 'SmeltUnion418::M1(smelt_union_arm) => smelt_union_arm.has_many }).unwrap_or(false)')
e('remeda', 'free', 'pipe.rs', '"next", || _smelt_tmp_38.clone().into_smelt_unknown()) } }).clone();', '"next", || _smelt_tmp_38.clone().into_smelt_unknown()) } });')
e('remeda', ('shared', 'element'), 'pipe.rs', '_smelt_tmp_21 = lazy_sequence.borrow()[_smelt_tmp_17].clone();', 'let smelt_seq = lazy_sequence.borrow(); let mut lazy_fn: &SmeltUnknown = &smelt_seq[_smelt_tmp_17];')
e('remeda', ('shared', 'element'), 'pipe.rs', '    lazy_fn = _smelt_tmp_21;\n', '')
e('remeda', ('shared', 'element'), 'pipe.rs', '&smelt_get_unknown_field(&lazy_fn, "index")', '&smelt_get_unknown_field(lazy_fn, "index")', 2)
e('remeda', ('shared', 'element'), 'pipe.rs', 'smelt_get_unknown_field(&lazy_fn, "items")', 'smelt_get_unknown_field(lazy_fn, "items")')
e('remeda', ('shared', 'element'), 'pipe.rs', 'match &mut lazy_fn { SmeltUnknown::Object(smelt_map)', 'match &mut lazy_fn.clone() { SmeltUnknown::Object(smelt_map)')

# --- es-toolkit
o = lambda i: 'order = orders.borrow().get({ let smelt_normalized = %s; usize::try_from(smelt_normalized).unwrap_or(usize::MAX) }).cloned().unwrap_or_else(|| JsString::new());' % i
n = lambda i: 'order = match smelt_orders.get({ let smelt_normalized = %s; usize::try_from(smelt_normalized).unwrap_or(usize::MAX) }) { Some(smelt_order) => smelt_order, None => { smelt_no_order = JsString::new(); &smelt_no_order } };' % i
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', '    let mut order: JsString;\n    let mut criterion: SmeltUnknown;\n', '    let smelt_orders = orders.borrow(); let smelt_criteria = criteria.borrow();\n    let mut criterion: &SmeltUnknown;\n')
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', '    _smelt_tmp_15 = orders_length > i;', '    let smelt_no_order; let order: &JsString;\n    _smelt_tmp_15 = orders_length > i;')
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', o('i'), n('i'))
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', o('_smelt_tmp_17'), n('_smelt_tmp_17'))
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', 'criterion = criteria.borrow()[i as usize].clone();', 'criterion = &smelt_criteria[i as usize];')
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', 'match &criterion {', 'match criterion {')
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', '_smelt_tmp_23 = { let smelt_source_value = criterion;', '_smelt_tmp_23 = { let smelt_source_value = criterion.clone();')
e('es-toolkit', ('shared', 'element'), 'orderBy.rs', ', &criterion)', ', criterion)', 2)
e('es-toolkit', ('shared', 'element'), 'compareValues.rs', 'b: Any1, order: JsString)', 'b: Any1, order: &JsString)')
e('es-toolkit', ('shared', 'element'), 'compareValues.rs', 'order == "asc"', '*order == "asc"')
e('es-toolkit', ('shared', 'element'), 'uniqWith.rs', '    let mut item: T;\n', '')
e('es-toolkit', ('shared', 'element'), 'uniqWith.rs', 'item = arr.borrow()[i].clone();', 'let smelt_arr = arr.borrow(); let item: &T = &smelt_arr[i];')
e('es-toolkit', ('shared', 'element'), 'uniqWith.rs', '    let item = item.clone();\n', '', 2)
e('es-toolkit', ('shared', 'element'), 'uniqWith.rs', 'are_items_equal(closure_arg_0, &item)', 'are_items_equal(closure_arg_0, item)', 2)
e('es-toolkit', ('shared', 'element'), 'uniqWith.rs', '_smelt_tmp_9 = ::std::rc::Rc::new({', 'let smelt_unused = ::std::rc::Rc::new({')
e('es-toolkit', 'free', 'cloneDeepWith.rs', '    key = keys[i].clone();', '    let key: &SmeltUnknown = &keys[i];')
e('es-toolkit', 'free', 'isEqualWith.rs', '    prop_key = a_keys[i_2].clone();', '    let prop_key: &SmeltUnknown = &a_keys[i_2];')
e('es-toolkit', 'free', 'isEqualWith.rs', 'smelt_unknown_absences(prop_key)', 'smelt_unknown_absences(prop_key.clone())', None)

# --- hono
M = 'main.rs'
e('hono', ('shared', 'one'), M, '._children.clone().get(', '._children.get(', None)
e('hono', ('shared', 'one'), M, 'smelt_for_in_record_keys(&child.0.borrow()._children.clone())', 'smelt_for_in_record_keys(&child.0.borrow()._children)')
e('hono', ('shared', 'field'), M, '    m = node_1.0.borrow()._methods.borrow().get(i).cloned().unwrap_or_else(|| smelt_throw_absent("Cannot read properties of undefined"));', '    let smelt_node = node_1.0.borrow(); let smelt_methods = smelt_node._methods.borrow(); let m = smelt_methods.get(i).unwrap_or_else(|| smelt_throw_absent("Cannot read properties of undefined"));')
e('hono', ('shared', 'one'), M, '    _smelt_tmp_33 = _smelt_tmp_46.0.borrow().params.clone();\n', '')
e('hono', ('shared', 'one'), M, '_smelt_tmp_33.insert(key, _smelt_tmp_43);', '_smelt_tmp_46.0.borrow().params.insert(key, _smelt_tmp_43);')
e('hono', ('shared', 'element'), M, '    node_1 = cur_nodes.borrow()[j].clone();', '    let smelt_nodes = cur_nodes.borrow(); let node_1: &Node<T> = &smelt_nodes[j];')
e('hono', ('shared', 'field'), M, '    _smelt_tmp_69 = node_1.0.borrow()._patterns.clone();', '    let smelt_node = node_1.0.borrow(); let _smelt_tmp_69 = &smelt_node._patterns;')
e('hono', ('shared', 'element'), M, '    child = _smelt_tmp_69.borrow()[_smelt_tmp_70].clone();', '    let smelt_patterns = _smelt_tmp_69.borrow(); let child: &Node<T> = &smelt_patterns[_smelt_tmp_70];')
e('hono', ('shared', 'element'), M, 'let smelt_push_item = child;', 'let smelt_push_item = child.clone();', None)
e('hono', ('shared', 'field'), M, '    pattern = child.0.borrow()._pattern.clone().unwrap_or_else(', '    let smelt_child = child.0.borrow(); let pattern: &SmeltUnion5 = smelt_child._pattern.as_ref().unwrap_or_else(')
e('hono', ('shared', 'field'), M, 'matches!(&pattern, SmeltUnion5::M0(_))', 'matches!(pattern, SmeltUnion5::M0(_))')
e('hono', ('shared', 'field'), M, '!(pattern.into_smelt_unknown().js_strict_eq(&SmeltUnknown::String("*".into())));', '!(pattern.clone().into_smelt_unknown().js_strict_eq(&SmeltUnknown::String("*".into()))); drop(smelt_child);')
e('hono', ('shared', 'field'), M, '    _smelt_tmp_94 = match pattern {', '    let _smelt_tmp_94 = match pattern {')
e('hono', ('shared', 'field'), M, '    matcher = _smelt_tmp_94.2.clone();', '    matcher = _smelt_tmp_94.2.clone(); drop(smelt_child);')
e('hono', ('shared', 'one'), 'url.rs', 'paths.borrow().get(0).cloned().unwrap_or_else(|| JsString::new()) == ""', 'paths.borrow().get(0).is_none_or(|smelt_first| *smelt_first == "")')
e('hono', 'free', M, '    part = parts[i].clone();', '    let part: &JsString = &parts[i];')
e('hono', 'free', M, '_children.clone().get(&part)', '_children.clone().get(part)', None)
e('hono', 'free', M, '_children.get(&part)', '_children.get(part)', None)
e('hono', 'free', M, '_smelt_tmp_91 = part != "";', '_smelt_tmp_91 = *part != "";')
e('hono', 'free', M, '.test(&part)', '.test(part)', None)
e('hono', 'free', M, '    _smelt_tmp_74 = SMELT_GLOBAL_EMPTY_PARAMS_8.with(|smelt_value| smelt_value.borrow().clone());\n', '')
e('hono', 'free', M, 'SmeltUnknown::String(smelt_value.into()) }).js_strict_eq(&_smelt_tmp_74);', 'SmeltUnknown::String(smelt_value.into()) }); let _smelt_tmp_75 = SMELT_GLOBAL_EMPTY_PARAMS_8.with(|smelt_value| _smelt_tmp_75.js_strict_eq(&smelt_value.borrow()));')
e('hono', 'free', M, '    _smelt_tmp_75 = node_1.0.borrow()._params', '    let _smelt_tmp_75 = node_1.0.borrow()._params')

# --- app
e('app', ('shared', 'element'), 'pricing.rs', '    line_1 = _smelt_tmp_3.borrow()[_smelt_tmp_4].clone();', '    let smelt_lines = _smelt_tmp_3.borrow(); let line_1: &Line = &smelt_lines[_smelt_tmp_4];')
e('app', ('shared', 'element'), 'pricing.rs', 'fn line_total(line_1: Line)', 'fn line_total(line_1: &Line)')
e('app', ('shared', 'element'), 'stock.rs', '    line_1 = _smelt_tmp_5.borrow()[_smelt_tmp_6].clone();', '    let smelt_lines = _smelt_tmp_5.borrow(); let line_1: &Line = &smelt_lines[_smelt_tmp_6];')
e('app', ('shared', 'element'), 'stock.rs', 'stock: SmeltJsMap<JsString, f64>, line_1: Line) -> ()', 'stock: SmeltJsMap<JsString, f64>, line_1: &Line) -> ()')
e('app', ('shared', 'element'), 'report.rs', '    priced = all.borrow()[_smelt_tmp_8].clone();\n    _smelt_tmp_11 = priced.order.clone();\n    _smelt_tmp_12 = _smelt_tmp_11.customer.clone();\n', '    let smelt_all = all.borrow(); let priced: &Priced = &smelt_all[_smelt_tmp_8]; let _smelt_tmp_12 = &priced.order.customer;\n')
e('app', ('shared', 'element'), 'report.rs', 'fn add(mut row: Row, priced: Priced)', 'fn add(mut row: Row, priced: &Priced)')
e('app', ('shared', 'one'), 'report.rs', '    label = _smelt_tmp_23.borrow()[_smelt_tmp_24].clone();\n    _smelt_tmp_27 = JsString::from("  ") + &label;', '    _smelt_tmp_27 = JsString::from("  ") + &_smelt_tmp_23.borrow()[_smelt_tmp_24];')
e('app', 'free', 'orders.rs', 'let sku: JsString = _smelt_tmp_3.get(0).cloned().unwrap_or_else', 'let sku: &JsString = _smelt_tmp_3.get(0).unwrap_or_else')
e('app', 'free', 'orders.rs', 'let count: Option<JsString> = (usize::try_from(1_i64).ok()).and_then(|smelt_index| _smelt_tmp_3.get(smelt_index).cloned());', 'let count: Option<&JsString> = (usize::try_from(1_i64).ok()).and_then(|smelt_index| _smelt_tmp_3.get(smelt_index));')
e('app', 'free', 'orders.rs', 'smelt_js_string_to_number(&smelt_value)', 'smelt_js_string_to_number(smelt_value)')
e('app', 'free', 'orders.rs', 'fn normalize(text: JsString)', 'fn normalize(text: &JsString)')
e('app', 'free', 'orders.rs', '    row = _smelt_tmp_5[_smelt_tmp_6].clone();\n', '    let row: &JsString = &_smelt_tmp_5[_smelt_tmp_6];\n')
e('app', 'free', 'orders.rs', 'fn parse_order(row: JsString)', 'fn parse_order(row: &JsString)')
e('app', 'free', 'orders.rs', 'let smelt_haystack = &row;', 'let smelt_haystack = row;')
# The fields of the row move out of the vector split() made.
e('app', 'free', 'orders.rs', '_smelt_tmp_3: Vec<JsString>', '_smelt_tmp_3: Vec<JsString>')
e('app', 'free', 'orders.rs', '    id = (usize::try_from(0_i64).ok()).and_then(|smelt_index| fields.get(smelt_index).cloned());', '    let mut smelt_fields = fields.into_iter(); id = smelt_fields.next();')
for i in (1, 2, 3): e('app', 'free', 'orders.rs', f'fields.get({i}).cloned().unwrap_or_else', 'smelt_fields.next().unwrap_or_else')

VARIANTS = {'shared': lambda c: c[0] == 'shared', 'free': lambda c: c == 'free', 'both': lambda c: True,
            'one': lambda c: c == ('shared', 'one'), 'field': lambda c: c == ('shared', 'field'), 'element': lambda c: c == ('shared', 'element')}
ONLY = {'order': ('orderBy.rs', 'compareValues.rs'), 'uniq': ('uniqWith.rs',)}
for k in ONLY: VARIANTS[k] = VARIANTS['element']
for lib, edits in E.items():
    for variant, wants in VARIANTS.items():
        if variant in ONLY and lib != 'es-toolkit': continue
        if variant in ('one', 'field') and not any(wants(c[0]) for c in edits): continue
        out = ROOT / f'{lib}-{variant}'; shutil.rmtree(out, ignore_errors=True); shutil.copytree(ROOT / f'{lib}-b0', out)
        for cls, file, old, new, count in edits:
            if file == 'uniqWith.rs' and variant != 'uniq': continue  # the element is a number here: a copy is cheaper than a borrow
            if not wants(cls) or variant in ONLY and file not in ONLY[variant]: continue
            hit = 0
            for f in sorted((out / 'src').glob('*.rs')) if file == '*' else [out / 'src' / file]:
                t = f.read_text(); a = t.index('fn main()') if f.name == 'main.rs' else 0
                k = t[a:].count(old); hit += k
                if k: f.write_text(t[:a] + t[a:].replace(old, new))
            if count is not None and hit != count: print(f'{lib} {variant} {file}: {hit} not {count}: {old[:90]!r}')
        print(lib, variant, 'done')
