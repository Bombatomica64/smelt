// Python's `repr`, for what Python's `print` shows inside a container, and
// Python's `json.dumps` text (the same per-type dispatch, see below).
//
// `print(x)` writes `str(x)`, and `str` of a list, tuple, dict or set is
// built from the `repr` of each element: strings quoted (`'a'`), booleans
// `True`/`False`, `None`, floats as `repr(float)`. Rust's `Debug` spells all
// of those differently (`"a"`, `true`, `Some(..)`), so the emitter routes a
// printed container through this trait instead.

// @smelt:item SmeltPyRepr when py_repr
/// Python's `repr` of a value.
#[allow(dead_code)]
trait SmeltPyRepr {
    //~ The text `repr(self)` answers.
    fn py_repr(&self) -> String;
    //~ The text `str(self)` answers, which is the `repr` for every value but a
    //~ string and an exception.
    fn py_str(&self) -> String { self.py_repr() }
}

impl SmeltPyRepr for i64 { fn py_repr(&self) -> String { self.to_string() } }
// @smelt:if int32_values
impl SmeltPyRepr for i32 { fn py_repr(&self) -> String { self.to_string() } }
// @smelt:end
impl SmeltPyRepr for f64 { fn py_repr(&self) -> String { smelt_py_float_repr(*self) } }
impl SmeltPyRepr for bool { fn py_repr(&self) -> String { if *self { "True".to_owned() } else { "False".to_owned() } } }
impl SmeltPyRepr for () { fn py_repr(&self) -> String { "None".to_owned() } }
//~ The empty tuple: Rust's `()` is `None`.
impl SmeltPyRepr for [(); 0] { fn py_repr(&self) -> String { "()".to_owned() } }
impl<T: SmeltPyRepr> SmeltPyRepr for Option<T> {
    fn py_repr(&self) -> String { self.as_ref().map_or_else(|| "None".to_owned(), SmeltPyRepr::py_repr) }
    fn py_str(&self) -> String { self.as_ref().map_or_else(|| "None".to_owned(), SmeltPyRepr::py_str) }
}
impl<T: SmeltPyRepr + ?Sized> SmeltPyRepr for ::std::rc::Rc<T> { fn py_repr(&self) -> String { (**self).py_repr() } fn py_str(&self) -> String { (**self).py_str() } }
//~ A borrowed value has its referent's text: a closure parameter taken by
//~ reference is formatted as `SmeltPyRepr::py_str(&param)`.
impl<T: SmeltPyRepr + ?Sized> SmeltPyRepr for &T { fn py_repr(&self) -> String { (**self).py_repr() } fn py_str(&self) -> String { (**self).py_str() } }
//~ A parameter that its function changes is a `&mut`.
impl<T: SmeltPyRepr + ?Sized> SmeltPyRepr for &mut T { fn py_repr(&self) -> String { (**self).py_repr() } fn py_str(&self) -> String { (**self).py_str() } }

impl SmeltPyRepr for String {
    fn py_str(&self) -> String { self.clone() }
    fn py_repr(&self) -> String { smelt_py_str_repr(self) }
}

/// `[a, b]` from the `repr` of each item.
#[allow(dead_code)]
fn smelt_py_repr_items<'a, T: SmeltPyRepr + 'a>(items: impl IntoIterator<Item = &'a T>) -> String {
    items.into_iter().map(SmeltPyRepr::py_repr).collect::<Vec<_>>().join(", ")
}

impl<T: SmeltPyRepr> SmeltPyRepr for Vec<T> { fn py_repr(&self) -> String { format!("[{}]", smelt_py_repr_items(self)) } }

// @smelt:if record
impl<K: SmeltPyRepr + Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V: SmeltPyRepr + Clone> SmeltPyRepr for SmeltRecord<K, V> {
    fn py_repr(&self) -> String {
        // @smelt:if py_wide
        if let Some(wide) = self.wide_dict() { return wide.entries.py_repr(); }
        // @smelt:end
        format!("{{{}}}", self.iter().map(|(key, value)| format!("{}: {}", key.py_repr(), value.py_repr())).collect::<Vec<_>>().join(", "))
    }
}
// @smelt:end
// @smelt:if dep_indexmap
impl<K: SmeltPyRepr, V: SmeltPyRepr> SmeltPyRepr for ::indexmap::IndexMap<K, V> {
    fn py_repr(&self) -> String {
        format!("{{{}}}", self.iter().map(|(key, value)| format!("{}: {}", key.py_repr(), value.py_repr())).collect::<Vec<_>>().join(", "))
    }
}
// @smelt:end

/// A tuple's `repr`: `(a,)` for one element, `(a, b)` for more.
//~ Each element is bound under its own `smelt_*` name: a `let` binding may not
//~ shadow a tuple struct, and the program may declare a class named like a type
//~ parameter (`class A`, E0530).
macro_rules! smelt_py_repr_tuple {
    ($($name:ident $value:ident),+) => {
        impl<$($name: SmeltPyRepr),+> SmeltPyRepr for ($($name,)+) {
            fn py_repr(&self) -> String {
                let ($($value,)+) = self;
                let items = [$($value.py_repr()),+];
                if items.len() == 1 { format!("({},)", items[0]) } else { format!("({})", items.join(", ")) }
            }
        }
    };
}
smelt_py_repr_tuple!(A smelt_a);
smelt_py_repr_tuple!(A smelt_a, B smelt_b);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f);
// @smelt:if long_tuple
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j, K smelt_k);
smelt_py_repr_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j, K smelt_k, L smelt_l);
// @smelt:end

// @smelt:if smelt_list
impl<T: SmeltPyRepr> SmeltPyRepr for SmeltList<T> { fn py_repr(&self) -> String { /*@if py_wide*/if let Some(wide) = smelt_py_ahead(&self.values) { return SmeltPyRepr::py_repr(&wide); } /*@end*/format!("[{}]", smelt_py_repr_items(self.borrow().iter())) } }
// @smelt:end
// @smelt:if prim_set
impl<T: SmeltPyRepr> SmeltPyRepr for SmeltPrimSet<T> {
    fn py_repr(&self) -> String {
        // @smelt:if py_wide
        if let Some(wide) = self.wide_set() { return wide.members.py_repr(); }
        // @smelt:end
        let items = smelt_py_repr_items(self.store.borrow().entries.iter());
        if items.is_empty() { "set()".to_owned() } else { format!("{{{items}}}") }
    }
}
// @smelt:end
// @smelt:if js_keyed
//~ A set or a dict whose items have no hash of their own: a float, a tuple.
impl<T: SmeltPyRepr> SmeltPyRepr for SmeltJsSet<T> {
    fn py_repr(&self) -> String {
        // @smelt:if py_wide
        if let Some(wide) = self.wide_set() { return wide.members.py_repr(); }
        // @smelt:end
        let items = smelt_py_repr_items(self.store.borrow().entries.iter());
        if items.is_empty() { "set()".to_owned() } else { format!("{{{items}}}") }
    }
}
impl<K: SmeltPyRepr, V: SmeltPyRepr> SmeltPyRepr for SmeltJsMap<K, V> {
    fn py_repr(&self) -> String {
        // @smelt:if py_wide
        if let Some(wide) = self.wide_dict() { return wide.entries.py_repr(); }
        // @smelt:end
        format!("{{{}}}", self.store.borrow().entries.iter().map(|(key, value)| format!("{}: {}", key.py_repr(), value.py_repr())).collect::<Vec<_>>().join(", "))
    }
}
// @smelt:end

// Python's `json.dumps(value)`, by type.
//
// CPython's encoder differs from `JSON.stringify` in every default of its arguments: items are
// separated by `", "` and keys by `": "`, a float keeps its `repr` (`2.0`, not
// `2`), a non-finite float is `NaN`/`Infinity`/`-Infinity`, and
// `ensure_ascii=True` escapes everything outside printable ASCII as `\uXXXX`
// (a surrogate pair above the BMP). The value's static Python type decides the
// form, so an `int` and a `float` stay distinct where an erased number could
// not tell them apart.

/// The JSON text written so far, and what it could not write.
//~ Each flag is a keyword of `json.dumps`.
#[allow(dead_code, clippy::struct_excessive_bools)]
#[derive(Default)]
struct SmeltPyJsonText {
    text: String,
    //~ What `CPython` raises for the first value or key that has no JSON form, or that
    //~ does not compare with another key.
    refused: Option<Box<dyn ::std::error::Error>>,
    // @smelt:if py_json_options
    sort_keys: bool,
    //~ `ensure_ascii=False`.
    keeps_unicode: bool,
    //~ `allow_nan=False`.
    finite_only: bool,
    skips_keys: bool,
    //~ Whether the program says the layout: one of the next two is there.
    is_laid_out: bool,
    //~ The text after an item and after a key, where the program says it.
    separators: Option<(String, String)>,
    //~ What one nesting level indents by, where each item has its own line, and
    //~ how many levels are open.
    indent: Option<String>,
    depth: usize,
    // @smelt:end
    // @smelt:if py_json_default
    //~ What is asked for the value that stands for one with no JSON form, and
    //~ those it is answering for.
    default: Option<SmeltPyValue>,
    answering: Vec<SmeltPyValue>,
    // @smelt:end
}
impl ::std::ops::Deref for SmeltPyJsonText {
    type Target = String;
    fn deref(&self) -> &String { &self.text }
}
impl ::std::ops::DerefMut for SmeltPyJsonText {
    fn deref_mut(&mut self) -> &mut String { &mut self.text }
}

/// Python's `json.dumps` encoding of a value.
#[allow(dead_code)]
trait SmeltPyJson {
    //~ Append the JSON text of `self` to `out`.
    fn py_json(&self, out: &mut SmeltPyJsonText);
}

/// A dict key `json.dumps` accepts: its JSON object key text, quoted.
#[allow(dead_code)]
trait SmeltPyJsonKey {
    //~ Append the quoted key `json.dumps` writes for `self`.
    fn py_json_key(&self, out: &mut SmeltPyJsonText);
    // @smelt:if py_json_options
    //~ Whether `sort_keys=True` writes `self` before `other`.
    fn py_json_before(&self, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>>;
    //~ Whether JSON has a text for it as a key: any key of these types.
    fn py_json_is_key(&self) -> bool { true }
    // @smelt:end
}

/// `json.dumps(value)` with the default arguments.
#[allow(dead_code)]
fn smelt_py_json_dumps<T: SmeltPyJson + ?Sized>(value: &T) -> String { SmeltPyJsonText::new().dumps(value) }

// @smelt:if py_value
/// The same of a value that may hold one JSON has no form for: a `TypeError`.
#[allow(dead_code)]
fn smelt_py_json_try_dumps<T: SmeltPyJson + ?Sized>(value: &T) -> Result<String, Box<dyn ::std::error::Error>> { SmeltPyJsonText::new().try_dumps(value) }
// @smelt:end

#[allow(dead_code)]
impl SmeltPyJsonText {
    fn new() -> Self { <Self as Default>::default() }
    // @smelt:if py_json_options
    fn sort_keys(self, sort_keys: bool) -> Self { Self { sort_keys, ..self } }
    fn ensure_ascii(self, ensure_ascii: bool) -> Self { Self { keeps_unicode: !ensure_ascii, ..self } }
    fn allow_nan(self, allow_nan: bool) -> Self { Self { finite_only: !allow_nan, ..self } }
    fn skipkeys(self, skips_keys: bool) -> Self { Self { skips_keys, ..self } }
    fn separators(self, separators: &(String, String)) -> Self { Self { separators: Some(separators.clone()), is_laid_out: true, ..self } }
    fn indent(self, indent: &str) -> Self { Self { indent: Some(indent.to_owned()), is_laid_out: true, ..self } }
    // @smelt:end
    // @smelt:if py_json_default
    fn default(self, default: &SmeltPyValue) -> Self { Self { default: Some(default.clone()), ..self } }
    // @smelt:end
    fn dumps<T: SmeltPyJson + ?Sized>(mut self, value: &T) -> String {
        value.py_json(&mut self);
        self.text
    }
    fn try_dumps<T: SmeltPyJson + ?Sized>(mut self, value: &T) -> Result<String, Box<dyn ::std::error::Error>> {
        value.py_json(&mut self);
        self.refused.map_or(Ok(self.text), Err)
    }
    //~ A list or a dictionary starts, `[` or `{`.
    fn open(&mut self, mark: char) {
        self.push(mark);
        // @smelt:if py_json_options
        self.depth += 1;
        // @smelt:end
    }
    //~ One more item follows.
    fn next_item(&mut self, is_first: bool) {
        // @smelt:if py_json_options
        if self.is_laid_out { return self.next_line(is_first); }
        // @smelt:end
        if !is_first { self.push_str(", "); }
    }
    //~ The key is written, its value follows.
    fn after_key(&mut self) {
        // @smelt:if py_json_options
        if let Some((_, after)) = &self.separators { return self.text.push_str(after); }
        // @smelt:end
        self.push_str(": ");
    }
    //~ It ends, `]` or `}`.
    fn close(&mut self, mark: char, is_empty: bool) {
        // @smelt:if py_json_options
        self.depth -= 1;
        if self.is_laid_out && !is_empty { self.start_line(); }
        // @smelt:else
//=         let _ = is_empty;
        // @smelt:end
        self.push(mark);
    }
    // @smelt:if py_json_options
    //~ One more item follows, in the layout the program says.
    fn next_line(&mut self, is_first: bool) {
        if !is_first {
            let after = self.separators.as_ref().map_or_else(|| if self.indent.is_some() { "," } else { ", " }, |(item, _)| item.as_str());
            self.text.push_str(after);
        }
        self.start_line();
    }
    fn start_line(&mut self) {
        let Some(indent) = &self.indent else { return };
        self.text.push('\n');
        for _ in 0..self.depth { self.text.push_str(indent); }
    }
    // @smelt:end
    //~ An `int`, as its digits.
    fn number(&mut self, value: &impl ::std::fmt::Display) { let _ = ::std::fmt::Write::write_fmt(&mut self.text, format_args!("{value}")); }
    //~ A float: its `repr`, or `CPython`'s spelling of a non-finite value.
    fn float(&mut self, value: f64) {
        // @smelt:if py_json_options
        if self.finite_only && !value.is_finite() {
            self.refused.get_or_insert_with(|| smelt_py_value_error(&format!("Out of range float values are not JSON compliant: {}", smelt_py_float_repr(value))));
        }
        // @smelt:end
        self.push_str(&if value.is_nan() { "NaN".to_owned() } else if value.is_infinite() { if value > 0.0 { "Infinity".to_owned() } else { "-Infinity".to_owned() } } else { smelt_py_float_repr(value) });
    }
    // @smelt:if py_value
    //~ A value that JSON has no form for: what `default` answers for it, or an error.
    fn other(&mut self, value: &SmeltPyValue) {
        // @smelt:if py_json_default
        if let Some(default) = self.default.clone() {
            if self.refused.is_some() { return; }
            if self.answering.iter().any(|held| held.is_same(value)) {
                self.refused = Some(smelt_py_value_error("Circular reference detected"));
                return;
            }
            match smelt_py_call_method(&default, "__call__", ::std::slice::from_ref(value), &[]) {
                Ok(answer) => {
                    self.answering.push(value.clone());
                    answer.py_json(self);
                    self.answering.pop();
                }
                Err(error) => self.refused = Some(error),
            }
            return;
        }
        // @smelt:end
        self.refuse(&format!("Object of type {} is not JSON serializable", value.type_name()));
    }
    //~ Remember why the value cannot be written: the first reason is the one raised.
    fn refuse(&mut self, message: &String) {
        self.refused.get_or_insert_with(|| SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(message)]).into_error());
    }
    // @smelt:end
}

/// Append `text` as a JSON string the way `CPython`'s encoder writes it.
#[allow(dead_code)]
fn smelt_py_json_string(text: &str, out: &mut SmeltPyJsonText) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(ch),
            // @smelt:if py_json_options
            '\u{7f}'.. if out.keeps_unicode => out.push(ch),
            // @smelt:end
            ch => {
                let mut units = [0_u16; 2];
                for unit in ch.encode_utf16(&mut units) {
                    let _ = ::std::fmt::Write::write_fmt(&mut out.text, format_args!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

/// Append the items of a sequence as `[a, b]`.
#[allow(dead_code)]
fn smelt_py_json_items<'a, T: SmeltPyJson + 'a>(items: impl IntoIterator<Item = &'a T>, out: &mut SmeltPyJsonText) {
    out.open('[');
    let mut is_empty = true;
    for item in items {
        out.next_item(::std::mem::take(&mut is_empty));
        item.py_json(out);
    }
    out.close(']', is_empty);
}

/// Append the entries of a dict as `{"k": v}`.
#[allow(dead_code)]
fn smelt_py_json_entries<'a, K: SmeltPyJsonKey + 'a, V: SmeltPyJson + 'a>(entries: impl IntoIterator<Item = (&'a K, &'a V)>, out: &mut SmeltPyJsonText) {
    // @smelt:if py_json_options
    let mut entries = entries.into_iter().collect::<Vec<_>>();
    if out.sort_keys && let Err(error) = smelt_py_try_sort(&mut entries, false, |left, right| left.0.py_json_before(right.0)) {
        out.refused.get_or_insert(error);
    }
    // @smelt:end
    out.open('{');
    let mut is_empty = true;
    for (key, value) in entries {
        // @smelt:if py_json_options
        if out.skips_keys && !key.py_json_is_key() { continue; }
        // @smelt:end
        out.next_item(::std::mem::take(&mut is_empty));
        key.py_json_key(out);
        out.after_key();
        value.py_json(out);
    }
    out.close('}', is_empty);
}

//~ A parameter that its function changes is a `&mut`.
impl<T: SmeltPyJson + ?Sized> SmeltPyJson for &mut T { fn py_json(&self, out: &mut SmeltPyJsonText) { (**self).py_json(out); } }
impl SmeltPyJson for i64 { fn py_json(&self, out: &mut SmeltPyJsonText) { out.number(self); } }
impl SmeltPyJson for f64 { fn py_json(&self, out: &mut SmeltPyJsonText) { out.float(*self); } }
impl SmeltPyJson for bool { fn py_json(&self, out: &mut SmeltPyJsonText) { out.push_str(if *self { "true" } else { "false" }); } }
impl SmeltPyJson for () { fn py_json(&self, out: &mut SmeltPyJsonText) { out.push_str("null"); } }
impl SmeltPyJson for [(); 0] { fn py_json(&self, out: &mut SmeltPyJsonText) { out.push_str("[]"); } }
impl SmeltPyJson for String { fn py_json(&self, out: &mut SmeltPyJsonText) { smelt_py_json_string(self, out); } }
impl<T: SmeltPyJson> SmeltPyJson for Option<T> { fn py_json(&self, out: &mut SmeltPyJsonText) { match self { Some(value) => value.py_json(out), None => out.push_str("null") } } }
impl<T: SmeltPyJson + ?Sized> SmeltPyJson for ::std::rc::Rc<T> { fn py_json(&self, out: &mut SmeltPyJsonText) { (**self).py_json(out); } }
impl<T: SmeltPyJson> SmeltPyJson for Vec<T> { fn py_json(&self, out: &mut SmeltPyJsonText) { smelt_py_json_items(self, out); } }

impl SmeltPyJsonKey for String {
    fn py_json_key(&self, out: &mut SmeltPyJsonText) { smelt_py_json_string(self, out); }
    // @smelt:if py_json_options
    fn py_json_before(&self, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(self < other) }
    // @smelt:end
}
impl SmeltPyJsonKey for i64 {
    fn py_json_key(&self, out: &mut SmeltPyJsonText) { out.push('"'); out.number(self); out.push('"'); }
    // @smelt:if py_json_options
    fn py_json_before(&self, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(self < other) }
    // @smelt:end
}
impl SmeltPyJsonKey for f64 {
    fn py_json_key(&self, out: &mut SmeltPyJsonText) { out.push('"'); out.float(*self); out.push('"'); }
    // @smelt:if py_json_options
    fn py_json_before(&self, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(self < other) }
    // @smelt:end
}
impl SmeltPyJsonKey for bool {
    fn py_json_key(&self, out: &mut SmeltPyJsonText) { out.push_str(if *self { "\"true\"" } else { "\"false\"" }); }
    // @smelt:if py_json_options
    fn py_json_before(&self, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(self < other) }
    // @smelt:end
}

// @smelt:if record
impl<K: SmeltPyJsonKey + Eq + ::std::hash::Hash + Clone + SmeltPropertyKey, V: SmeltPyJson + Clone> SmeltPyJson for SmeltRecord<K, V> {
    fn py_json(&self, out: &mut SmeltPyJsonText) {
        let store = self.store.borrow();
        smelt_py_json_entries(store.entries().map(|entry| (&entry.key, &entry.value)), out);
    }
}
// @smelt:end
// @smelt:if dep_indexmap
impl<K: SmeltPyJsonKey, V: SmeltPyJson> SmeltPyJson for ::indexmap::IndexMap<K, V> { fn py_json(&self, out: &mut SmeltPyJsonText) { smelt_py_json_entries(self.iter(), out); } }
// @smelt:end

// @smelt:if js_keyed
impl<K: SmeltPyJsonKey, V: SmeltPyJson> SmeltPyJson for SmeltJsMap<K, V> {
    fn py_json(&self, out: &mut SmeltPyJsonText) { smelt_py_json_entries(self.store.borrow().entries.iter().map(|(key, value)| (key, value)), out); }
}
// @smelt:end

// @smelt:if py_value
//~ What the value holds decides; a type JSON has no form for raises.
impl SmeltPyJson for SmeltPyValue {
    fn py_json(&self, out: &mut SmeltPyJsonText) {
        match (self, self.parts()) {
            (Self::None, _) => ().py_json(out),
            (Self::Bool(flag), _) => flag.py_json(out),
            (Self::Int(int), _) => int.py_json(out),
            (Self::Float(float), _) => float.py_json(out),
            (Self::Str(text), _) => text.py_json(out),
            //~ A named tuple is the tuple it also is.
            (_, Some(SmeltPyParts::Tuple(items))) => items.py_json(out),
            (_, Some(SmeltPyParts::List(items))) if self.type_name() == "list" => items.py_json(out),
            (_, Some(SmeltPyParts::Dict(entries))) => smelt_py_json_entries(entries.iter().map(|(key, value)| (key, value)), out),
            _ => match (smelt_py_member_number(self), smelt_py_member_text(self)) {
                (Some(number), _) => number.py_json(out),
                (_, Some(text)) => text.py_json(out),
                (None, None) => out.other(self),
            },
        }
    }
}
impl SmeltPyJsonKey for SmeltPyValue {
    fn py_json_key(&self, out: &mut SmeltPyJsonText) {
        match self {
            Self::None => out.push_str("\"null\""),
            Self::Bool(flag) => flag.py_json_key(out),
            Self::Int(int) => int.py_json_key(out),
            Self::Float(float) => float.py_json_key(out),
            Self::Str(text) => text.py_json_key(out),
            // @smelt:if py_int_enum
            Self::Object(_) | Self::Callable(_) if let Some(member) = self.member_value() => member.py_json_key(out),
            // @smelt:end
            Self::Object(_) | Self::Callable(_) => out.refuse(&format!("keys must be str, int, float, bool or None, not {}", self.type_name())),
        }
    }
    // @smelt:if py_json_options & py_int_enum
    fn py_json_is_key(&self) -> bool { !matches!(self, Self::Object(_) | Self::Callable(_)) || self.member_value().is_some() }
    // @smelt:end
    // @smelt:if py_json_options & !py_int_enum
//=     fn py_json_is_key(&self) -> bool { !matches!(self, Self::Object(_) | Self::Callable(_)) }
    // @smelt:end
    // @smelt:if py_json_options & py_value_ops
    fn py_json_before(&self, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { smelt_py_order(SmeltPyOrder::Lt, self, other) }
    // @smelt:end
    // @smelt:if py_json_options & !py_value_ops
//=     //~ No program sorts such keys without this.
//=     fn py_json_before(&self, _other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> { Ok(false) }
    // @smelt:end
}
// @smelt:end

/// A tuple is a JSON array.
//~ Each element has its own `smelt_*` binding (see `smelt_py_repr_tuple`).
macro_rules! smelt_py_json_tuple {
    ($($name:ident $value:ident),+) => {
        impl<$($name: SmeltPyJson),+> SmeltPyJson for ($($name,)+) {
            fn py_json(&self, out: &mut SmeltPyJsonText) {
                let ($($value,)+) = self;
                out.open('[');
                let mut is_empty = true;
                $(
                    out.next_item(::std::mem::take(&mut is_empty));
                    $value.py_json(out);
                )+
                out.close(']', is_empty);
            }
        }
    };
}
smelt_py_json_tuple!(A smelt_a);
smelt_py_json_tuple!(A smelt_a, B smelt_b);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f);
// @smelt:if long_tuple
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j, K smelt_k);
smelt_py_json_tuple!(A smelt_a, B smelt_b, C smelt_c, D smelt_d, E smelt_e, F smelt_f, G smelt_g, H smelt_h, I smelt_i, J smelt_j, K smelt_k, L smelt_l);
// @smelt:end

// @smelt:if smelt_list
impl<T: SmeltPyJson> SmeltPyJson for SmeltList<T> { fn py_json(&self, out: &mut SmeltPyJsonText) { smelt_py_json_items(self.borrow().iter(), out); } }
// @smelt:end

// @smelt:item-end
