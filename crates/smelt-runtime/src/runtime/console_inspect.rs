// `util.inspect`: the text `console.log` prints for a typed value.
//
// Per-program impls (a record's fields, a union's arms) are written by the
// emitter; everything here is fixed. The items are emitted together, after the
// program's own items, and only when a `console.log` reaches them.

// @smelt:item SmeltInspectContext
// @smelt:if inspect_styles
/// How far `util.inspect` draws, and whether hidden properties show.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SmeltInspectStyle {
    //~ `console.log(value)` and `%O`: two levels below the value.
    #[default]
    Console,
    //~ `%s`: the value alone.
    Shallow,
    //~ `%o`: four levels, an array with its `length`.
    Hidden,
    //~ `%j`: `JSON.stringify(value)`, empty for a value without a JSON text.
    Json,
    //~ `%i` and `%f`: `String(value)`.
    Text,
    //~ `%d`: the text of `Number(value)`.
    Number,
}

impl SmeltInspectStyle {
    //~ Whether the value is converted, not drawn.
    const fn converts(self) -> bool { matches!(self, Self::Json | Self::Text | Self::Number) }
}

// @smelt:end
/// `util.inspect` state for one `console.log` argument (Node's `ctx`).
#[derive(Default)]
struct SmeltInspectContext {
    //~ `ctx.indentationLvl`: the column the current entry starts at.
    indentation: usize,
    //~ `ctx.currentDepth`: depth of the container most recently entered.
    current_depth: usize,
    //~ `ctx.seen`: the containers being drawn, outermost first, by object id.
    seen: Vec<usize>,
    //~ `ctx.circular`: the containers found inside themselves; `<ref *n>` is
    //~ the n-th.
    circular: Vec<usize>,
// @smelt:if inspect_styles
    //~ `ctx.depth` and `ctx.showHidden`.
    style: SmeltInspectStyle,
    //~ The key of the property being converted, which a `toJSON` receives.
    key: String,
    //~ Whether the value is what a `toJSON` answered, which is not asked again.
    answered: bool,
// @smelt:end
}

impl SmeltInspectContext {
// @smelt:if inspect_styles
    //~ The deepest level a container is drawn at (`ctx.depth`).
    const fn deepest(&self) -> usize { match self.style { SmeltInspectStyle::Console => 2, SmeltInspectStyle::Shallow => 0, _ => 4 } }
// @smelt:else
//=     //~ The deepest level a container is drawn at (`ctx.depth`).
//=     const fn deepest(&self) -> usize { 2 }
// @smelt:end
// @smelt:if inspect_styles
    //~ Whether an object converts by its own `method` here.
    fn calls(&mut self, method: &str, depth: usize) -> bool {
        match (self.style, method) {
            (SmeltInspectStyle::Json, "toJSON") => !::std::mem::replace(&mut self.answered, true),
            (SmeltInspectStyle::Text | SmeltInspectStyle::Number, "toString") | (SmeltInspectStyle::Number, "valueOf") => true,
            (SmeltInspectStyle::Shallow, "toString") if depth == 0 => { self.style = SmeltInspectStyle::Text; true }
            _ => false,
        }
    }
    //~ The absent value `word`: no JSON text for `undefined`, and nothing
    //~ between the commas of an array's text.
    fn absent(&self, word: &str, depth: usize) -> String {
        match self.style {
            SmeltInspectStyle::Json if word == "undefined" => "",
            SmeltInspectStyle::Text | SmeltInspectStyle::Number if depth > 0 => "",
            SmeltInspectStyle::Number if word == "null" => "0",
            _ => word,
        }.to_owned()
    }
    fn number(&self, value: f64) -> String {
        match self.style {
            SmeltInspectStyle::Json if !value.is_finite() => "null".to_owned(),
            style if style.converts() => smelt_number_to_string(value),
            _ => smelt_console_number(value),
        }
    }
// @smelt:end
    //~ The `[Circular *n]` entry for a container that is already being drawn.
    fn circular_text(&mut self, identity: Option<usize>) -> Option<String> {
        let id = identity.filter(|id| self.seen.contains(id))?;
        let index = self.circular.iter().position(|known| *known == id).unwrap_or_else(|| { self.circular.push(id); self.circular.len() - 1 });
        Some(format!("[Circular *{}]", index + 1))
    }
    //~ Start drawing the entries of a container at `depth`.
    fn open(&mut self, identity: Option<usize>, depth: usize) {
        self.current_depth = depth;
        self.seen.extend(identity);
    }
    //~ Finish the entries of the container opened last: its `<ref *n>`, empty
    //~ for one that is not inside itself.
    fn close(&mut self, identity: Option<usize>) -> String {
        let Some(id) = identity else { return String::new() };
        self.seen.pop();
        self.circular.iter().position(|known| *known == id).map_or_else(String::new, |index| format!("<ref *{}>", index + 1))
    }
}

/// Node's `util.inspect`, implemented once per Rust storage type.
trait SmeltInspect {
    //~ Render this value as an inspected ENTRY at `depth` (`recurseTimes`).
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String;
    //~ Whether this value is a JavaScript number (grouped arrays right-align them).
    fn smelt_inspect_is_number(&self) -> bool { false }
    //~ Whether this value is an array hole, shown as an empty item.
    fn smelt_inspect_is_hole(&self) -> bool { false }
    //~ Render this value as a top-level `console.log` argument.
    fn smelt_console_text(&self) -> String { self.smelt_inspect(&mut SmeltInspectContext::default(), 0) }
}

// @smelt:if inspect_styles
/// `util.inspect(value)` in a style of its own, for one directive.
fn smelt_inspect_styled(value: &dyn SmeltInspect, style: SmeltInspectStyle) -> String {
    value.smelt_inspect(&mut SmeltInspectContext { style, ..SmeltInspectContext::default() }, 0)
}

/// `JSON.stringify(value)` as `%j` writes it.
fn smelt_inspect_json(value: &dyn SmeltInspect) -> String {
    let mut ctx = SmeltInspectContext { style: SmeltInspectStyle::Json, ..SmeltInspectContext::default() };
    let text = value.smelt_inspect(&mut ctx, 0);
    if !ctx.circular.is_empty() { "[Circular]".to_owned() } else if text.is_empty() { "undefined".to_owned() } else { text }
}

/// An array converted: its JSON, or its elements joined.
fn smelt_convert_array(ctx: &mut SmeltInspectContext, identity: Option<usize>, entries: &[&dyn SmeltInspect]) -> String {
    let json = ctx.style == SmeltInspectStyle::Json;
    if ctx.circular_text(identity).is_some() { return String::new(); }
    if !json { ctx.style = SmeltInspectStyle::Text; }
    ctx.open(identity, 0);
    let mut output = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        (ctx.key, ctx.answered) = (index.to_string(), false);
        let text = if entry.smelt_inspect_is_hole() { String::new() } else { entry.smelt_inspect(ctx, 1) };
        output.push(if json && text.is_empty() { "null".to_owned() } else { text });
    }
    let _ = ctx.close(identity);
    if json { format!("[{}]", output.join(",")) } else { output.join(",") }
}

/// An object converted: its JSON, or what `Object.prototype.toString` answers.
fn smelt_convert_object(ctx: &mut SmeltInspectContext, identity: Option<usize>, entries: &[(&str, &dyn SmeltInspect)]) -> String {
    if ctx.style != SmeltInspectStyle::Json { return "[object Object]".to_owned(); }
    if ctx.circular_text(identity).is_some() { return String::new(); }
    ctx.open(identity, 0);
    let mut out = "{".to_owned();
    for (key, entry) in entries {
        /*@if symbol*/if key.starts_with("__smelt_symbol") { continue; }/*@end*/
        (ctx.key, ctx.answered) = ((*key).to_owned(), false);
        let text = entry.smelt_inspect(ctx, 1);
        if text.is_empty() { continue; }
        if out.len() > 1 { out.push(','); }
        smelt_json_quote(JsString::from(*key), &mut out);
        out.push(':');
        out.push_str(&text);
    }
    let _ = ctx.close(identity);
    out.push('}');
    out
}

// @smelt:end
/// How one entry of a container is inspected, when not by its Rust type's own impl.
//~
//~ The emitter hands one for an element type whose JavaScript rendering differs
//~ from its Rust storage type's: a `(number | null)[]` stores `Option<f64>`,
//~ whose impl prints `undefined` for `None`, but the source's absent value is
//~ `null`. Every container impl is its `_with` helper over the element type's
//~ own `smelt_inspect`.
type SmeltInspector<'a, T> = &'a dyn Fn(&T, &mut SmeltInspectContext, usize) -> String;

/// One container entry, drawn by an inspector (`SmeltInspector`).
//~
//~ Only the rendering is the inspector's: whether the entry is a number (array
//~ column alignment) or a hole is a property of the value, answered by its own impl.
struct SmeltInspectWith<'a, T> {
    //~ The entry.
    value: &'a T,
    //~ How it is drawn.
    inspect: SmeltInspector<'a, T>,
}

impl<T: SmeltInspect> SmeltInspect for SmeltInspectWith<'_, T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { (self.inspect)(self.value, ctx, depth) }
    fn smelt_inspect_is_number(&self) -> bool { self.value.smelt_inspect_is_number() }
    fn smelt_inspect_is_hole(&self) -> bool { self.value.smelt_inspect_is_hole() }
}

/// The JavaScript `.length` of rendered text, in UTF-16 code units.
fn smelt_inspect_len(text: &str) -> usize { text.encode_utf16().count() }

/// `strEscape`: quote `value` the way `util.inspect` shows a string.
//~
//~ Single quotes unless the string contains one; then double quotes, then
//~ backticks, and single quotes with `\'` escapes when it contains all three.
fn smelt_inspect_quote(value: &str) -> String {
    let quote = smelt_inspect_quote_char(value);
    let mut out = String::with_capacity(value.len() + 2);
    out.push(quote);
    for ch in value.chars() { smelt_inspect_escape(&mut out, ch, quote); }
    out.push(quote);
    out
}

// @smelt:item-end
// @smelt:item smelt_inspect_string
/// The quote `strEscape` picks for `value`.
fn smelt_inspect_quote_char(value: &str) -> char {
    if !value.contains('\'') {
        '\''
    } else if !value.contains('"') {
        '"'
    } else if !value.contains('`') && !value.contains("${") {
        '`'
    } else {
        '\''
    }
}

/// Appends `ch` to a string quoted with `quote`, escaped as `strEscape` does.
fn smelt_inspect_escape(out: &mut String, ch: char, quote: char) {
    let code = ch as u32;
    match ch {
        '\u{8}' => out.push_str("\\b"),
        '\t' => out.push_str("\\t"),
        '\n' => out.push_str("\\n"),
        '\u{c}' => out.push_str("\\f"),
        '\r' => out.push_str("\\r"),
        '\\' => out.push_str("\\\\"),
        '\'' if quote == '\'' => out.push_str("\\'"),
        _ if code < 0x20 || (0x7f..0xa0).contains(&code) => out.push_str(&format!("\\x{code:02X}")),
        _ => out.push(ch),
    }
}

//~ The string entries are JavaScript strings (`JsString`), present only in a
//~ program that holds one.
// @smelt:if js_string
/// `strEscape` over a JavaScript string: a lone surrogate shows as its
/// `\uXXXX` escape in lowercase hex, as Node prints it.
fn smelt_inspect_quote_js(value: impl SmeltJsText) -> String {
    let value = value.as_js_str();
    let quote = smelt_inspect_quote_char(&value.to_string_lossy());
    let mut out = String::with_capacity(value.len() + 2);
    out.push(quote);
    for decoded in value.chars_lossless() {
        match decoded {
            Ok(ch) => smelt_inspect_escape(&mut out, ch, quote),
            Err(lone) => { let _ = ::std::fmt::Write::write_fmt(&mut out, format_args!("\\u{lone:04x}")); }
        }
    }
    out.push(quote);
    out
}

/// `formatPrimitive` for a string entry: a long multi-line string is split at
/// its newlines into `'line\n' +` pieces, one per row.
fn smelt_inspect_string(indentation: usize, value: impl SmeltJsText) -> String {
    let value = value.as_js_str();
    let length = value.len();
    if length > 16 && length + indentation + 4 > 80 {
        let units = value.units();
        let lines = units.split_inclusive(|unit| *unit == u16::from(b'\n')).collect::<Vec<_>>();
        if lines.len() > 1 {
            let separator = format!(" +\n{}", " ".repeat(indentation + 2));
            return lines.iter().map(|line| smelt_inspect_quote_js(JsStr::from_units(line))).collect::<Vec<_>>().join(&separator);
        }
    }
    smelt_inspect_quote_js(value)
}
// @smelt:end
// @smelt:item-end
// @smelt:item smelt_inspect_key

/// A property key: bare when it is an identifier (`/^[a-zA-Z_][a-zA-Z_0-9]*$/`) or a
/// symbol, quoted otherwise.
fn smelt_inspect_key(key: &str) -> String {
    /*@if symbol*/if let Some(symbol) = smelt_inspect_symbol_key(key) { return symbol; }/*@end*/
    let mut chars = key.chars();
    let identifier = chars.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|rest| rest.is_ascii_alphanumeric() || rest == '_');
    if identifier { key.to_owned() } else { smelt_inspect_quote(key) }
}

// @smelt:if js_string
/// Whether `key` is one the program gave its object, and no marker of the runtime's.
fn smelt_is_shown_key(key: &JsString) -> bool { !key.eq_str_prefix("__smelt")/*@if symbol*/ || smelt_inspect_symbol_key(&key.to_string_lossy()).is_some()/*@end*/ }
// @smelt:end

// @smelt:if symbol
/// `Symbol(s)`, when `key` is the key a symbol is stored under.
fn smelt_inspect_symbol_key(key: &str) -> Option<String> {
    if !key.starts_with("__smelt_symbol") { return None; }
    let Some(SmeltUnknown::Symbol(symbol)) = smelt_key_symbol_value_text(key) else { return None };
    Some(smelt_symbol_to_string(&symbol))
}

/// The entries of an object in the order of its keys: the symbols are the last.
fn smelt_symbols_last<'a>(entries: &[(&'a str, &'a dyn SmeltInspect)]) -> Vec<(&'a str, &'a dyn SmeltInspect)> {
    let (symbols, mut ordered): (Vec<_>, Vec<_>) = entries.iter().copied().partition(|(key, _)| key.starts_with("__smelt_symbol"));
    ordered.extend(symbols);
    ordered
}

// @smelt:end
/// `padStart`/`padEnd` to a JavaScript length.
fn smelt_inspect_pad(text: &str, width: usize, start: bool) -> String {
    let pad = " ".repeat(width.saturating_sub(smelt_inspect_len(text)));
    if start { format!("{pad}{text}") } else { format!("{text}{pad}") }
}

/// `groupArrayElements`: lay a long array of short entries out in columns.
//~
//~ `has_more` marks a trailing `... N more items` entry, which is kept out of
//~ the grid; `numbers` right-aligns the cells.
fn smelt_inspect_group(ctx: &SmeltInspectContext, output: Vec<String>, numbers: bool, has_more: bool) -> Vec<String> {
    let separator_space = 2usize;
    let output_length = if has_more { output.len() - 1 } else { output.len() };
    let data_len = output[..output_length].iter().map(|entry| smelt_inspect_len(entry)).collect::<Vec<_>>();
    let total_length = data_len.iter().map(|len| len + separator_space).sum::<usize>();
    let max_length = data_len.iter().copied().max().unwrap_or(0);
    let actual_max = max_length + separator_space;
    if actual_max * 3 + ctx.indentation < 80 && (total_length as f64 / actual_max as f64 > 5.0 || max_length <= 6) {
        let average_bias = (actual_max as f64 - total_length as f64 / output.len() as f64).sqrt();
        let biased_max = (actual_max as f64 - 3.0 - average_bias).max(1.0);
        let square = ((2.5 * biased_max * output_length as f64).sqrt() / biased_max + 0.5).floor();
        let columns = square
            .min(((80 - ctx.indentation) / actual_max) as f64)
            .min(12.0)
            .min(15.0) as usize;
        if columns <= 1 {
            return output;
        }
        let max_line_length = (0..columns)
            .map(|column| {
                (column..output.len())
                    .step_by(columns)
                    .filter_map(|index| data_len.get(index).copied())
                    .max()
                    .unwrap_or(0)
                    + separator_space
            })
            .collect::<Vec<_>>();
        let mut grouped = Vec::new();
        let mut row = 0;
        while row < output_length {
            let end = (row + columns).min(output_length);
            let mut line = String::new();
            for index in row..end - 1 {
                line.push_str(&smelt_inspect_pad(&format!("{}, ", output[index]), max_line_length[index - row], numbers));
            }
            let last = end - 1;
            if numbers {
                line.push_str(&smelt_inspect_pad(&output[last], max_line_length[last - row] - separator_space, true));
            } else {
                line.push_str(&output[last]);
            }
            grouped.push(line);
            row += columns;
        }
        if has_more {
            grouped.push(output[output_length].clone());
        }
        return grouped;
    }
    output
}

/// `reduceToSingleString`: join rendered entries on one line or one per line.
//~
//~ `array` is `Some(numbers)` for an array (which may be grouped first) and
//~ `None` for an object, map or set; `has_more` marks a trailing
//~ `... N more items` entry. `reference` is the container's `<ref *n>`
//~ (`SmeltInspectContext::close`).
fn smelt_inspect_reduce(ctx: &SmeltInspectContext, output: Vec<String>, reference: &str, open: &str, close: &str, depth: usize, array: Option<bool>, has_more: bool) -> String {
    let entries = output.len();
    let separator = if reference.is_empty() { "" } else { " " };
    let output = match array {
        Some(numbers) if entries > 6 => smelt_inspect_group(ctx, output, numbers, has_more),
        _ => output,
    };
    if ctx.current_depth.saturating_sub(depth) < 3 && entries == output.len() {
        let start = output.len() + ctx.indentation + smelt_inspect_len(reference) + smelt_inspect_len(open) + 10;
        let mut total = output.len() + start;
        let mut fits = total + output.len() <= 80;
        for entry in &output {
            if !fits {
                break;
            }
            total += smelt_inspect_len(entry);
            fits = total <= 80;
        }
        if fits {
            let joined = output.join(", ");
            if !joined.contains('\n') && !open.contains('\n') {
                return format!("{reference}{separator}{open} {joined} {close}");
            }
        }
    }
    let indentation = format!("\n{}", " ".repeat(ctx.indentation));
    format!("{reference}{separator}{open}{indentation}  {}{indentation}{close}", output.join(&format!(",{indentation}  ")))
}

/// The `... N more items` entry past `maxArrayLength` (100).
fn smelt_inspect_more(remaining: usize) -> String {
    format!("... {remaining} more item{}", if remaining > 1 { "s" } else { "" })
}

/// `formatArray`/`formatList`: an array (or tuple) of inspectable entries.
//~
//~ `identity` is the object id a container found inside itself is told by, here
//~ and in the functions below; `None` for a value that cannot hold itself.
fn smelt_inspect_array(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, entries: &[&dyn SmeltInspect]) -> String { smelt_inspect_items(ctx, depth, identity, "", entries) }

/// The elements of an array, or of a typed array of class `class`.
fn smelt_inspect_items(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, class: &str, entries: &[&dyn SmeltInspect]) -> String {
// @smelt:if inspect_styles
    if ctx.style.converts() { return smelt_convert_array(ctx, identity, entries); }
// @smelt:end
    if let Some(circular) = ctx.circular_text(identity) {
        return circular;
    }
    if entries.is_empty() {
// @smelt:if inspect_styles
        if ctx.style == SmeltInspectStyle::Hidden { return "[ [length]: 0 ]".to_owned(); }
// @smelt:end
        return if class.is_empty() { "[]".to_owned() } else { format!("{class}(0) []") };
    }
    if depth > ctx.deepest() {
        return format!("[{}]", if class.is_empty() { "Array" } else { class });
    }
    let depth = depth + 1;
    ctx.open(identity, depth);
    //~ A run of holes is one `<n empty items>` entry, which counts toward the
    //~ 100 shown entries like any other (`formatArray`).
    let mut output = Vec::new();
    let mut numbers = true;
    let mut index = 0;
    ctx.indentation += 2;
    while index < entries.len() && output.len() < 100 {
        let holes = entries[index..].iter().take_while(|entry| entry.smelt_inspect_is_hole()).count();
        if holes > 0 {
            output.push(format!("<{holes} empty item{}>", if holes == 1 { "" } else { "s" }));
            numbers = false;
            index += holes;
            continue;
        }
        numbers &= entries[index].smelt_inspect_is_number();
        output.push(entries[index].smelt_inspect(ctx, depth));
        index += 1;
    }
    ctx.indentation -= 2;
    let remaining = entries.len() - index;
    if remaining > 0 {
        output.push(smelt_inspect_more(remaining));
    }
// @smelt:if inspect_styles
    if ctx.style == SmeltInspectStyle::Hidden { output.push(format!("[length]: {}", entries.len())); }
// @smelt:end
    let reference = ctx.close(identity);
    let open = if class.is_empty() { "[".to_owned() } else { format!("{class}({}) [", entries.len()) };
    smelt_inspect_reduce(ctx, output, &reference, &open, "]", depth, Some(numbers), remaining > 0)
}

/// `formatRaw` over an object's own enumerable properties.
//~
//~ `constructor` is the class name Node prefixes (`Point { x: 1 }`), empty for
//~ a plain object.
fn smelt_inspect_object(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, constructor: &str, entries: &[(&str, &dyn SmeltInspect)]) -> String {
// @smelt:if inspect_styles
    if ctx.style.converts() { return smelt_convert_object(ctx, identity, entries); }
// @smelt:end
    if let Some(circular) = ctx.circular_text(identity) {
        return circular;
    }
    let open = if constructor.is_empty() { "{".to_owned() } else { format!("{constructor} {{") };
    if entries.is_empty() {
        return format!("{open}}}");
    }
    if depth > ctx.deepest() {
        return format!("[{}]", if constructor.is_empty() { "Object" } else { constructor });
    }
    /*@if symbol*/let entries = &smelt_symbols_last(entries);/*@end*/
    let entries = entries.iter().map(|(key, value)| (smelt_inspect_key(key), *value)).collect::<Vec<_>>();
    smelt_inspect_entries(ctx, depth, identity, &open, &entries)
}

/// The entries of an object, each with its key as it is drawn, after `open`.
fn smelt_inspect_entries(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, open: &str, entries: &[(String, &dyn SmeltInspect)]) -> String {
    let depth = depth + 1;
    ctx.open(identity, depth);
    let mut output = Vec::with_capacity(entries.len());
    for (key, value) in entries {
        ctx.indentation += 2;
        let text = value.smelt_inspect(ctx, depth);
        ctx.indentation -= 2;
        output.push(format!("{key}: {text}"));
    }
    let reference = ctx.close(identity);
    smelt_inspect_reduce(ctx, output, &reference, open, "}", depth, None, false)
}

// @smelt:if class_tags
/// `getPrefix`: the class name and, where it differs, the value of the
/// instance's `[Symbol.toStringTag]` (`Registry(2) [Map]`).
fn smelt_inspect_prefix(constructor: &str, size: &str, tag: &JsString) -> String {
    let tag = tag.to_string_lossy();
    if tag.is_empty() || tag == constructor { format!("{constructor}{size}") } else { format!("{constructor}{size} [{tag}]") }
}

// @smelt:end
/// `formatSet`/`formatMap`: a keyed collection with its `Set(n)`/`Map(n)` prefix.
//~
//~ Each entry is a value (a set) or a `key => value` pair (a map).
// @smelt:if container_classes
fn smelt_inspect_collection(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, kind: &str, entries: &[(&dyn SmeltInspect, Option<&dyn SmeltInspect>)]) -> String {
    smelt_inspect_contents(ctx, depth, identity, &SmeltInspectedInstance { constructor: kind, tag: &JsString::new(), properties: &[] }, entries)
}

/// The instance a container is the contents of: its class name, its tag and its
/// own properties.
struct SmeltInspectedInstance<'a> {
    constructor: &'a str,
    tag: &'a JsString,
    properties: &'a [(&'a str, &'a dyn SmeltInspect)],
}

/// `formatRaw` over an instance of a class that extends `Map` or `Set`: the
/// contents, then the own properties.
fn smelt_inspect_contents(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, instance: &SmeltInspectedInstance<'_>, entries: &[(&dyn SmeltInspect, Option<&dyn SmeltInspect>)]) -> String {
// @smelt:else
//= fn smelt_inspect_collection(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, kind: &str, entries: &[(&dyn SmeltInspect, Option<&dyn SmeltInspect>)]) -> String {
// @smelt:end
// @smelt:if inspect_styles
// @smelt:if container_classes
    if ctx.style.converts() { return if ctx.style == SmeltInspectStyle::Json { smelt_convert_object(ctx, identity, instance.properties) } else { format!("[object {}]", if instance.tag.is_empty() { instance.constructor.to_owned() } else { instance.tag.to_string_lossy() }) }; }
// @smelt:else
//=     if ctx.style.converts() { return if ctx.style == SmeltInspectStyle::Json { "{}".to_owned() } else { format!("[object {kind}]") }; }
// @smelt:end
// @smelt:end
    if let Some(circular) = ctx.circular_text(identity) {
        return circular;
    }
// @smelt:if container_classes
    let kind = smelt_inspect_prefix(instance.constructor, "", instance.tag);
    let open = format!("{} {{", smelt_inspect_prefix(instance.constructor, &format!("({})", entries.len()), instance.tag));
    if entries.is_empty() && instance.properties.is_empty() {
// @smelt:else
//=     let open = format!("{kind}({}) {{", entries.len());
//=     if entries.is_empty() {
// @smelt:end
        return format!("{open}}}");
    }
    if depth > ctx.deepest() {
        return format!("[{kind}]");
    }
    let depth = depth + 1;
    ctx.open(identity, depth);
    let shown = entries.len().min(100);
    let mut output = Vec::with_capacity(shown + 1);
    ctx.indentation += 2;
    for (key, value) in &entries[..shown] {
        let key_text = key.smelt_inspect(ctx, depth);
        match value {
            Some(value) => {
                let value_text = value.smelt_inspect(ctx, depth);
                output.push(format!("{key_text} => {value_text}"));
            }
            None => output.push(key_text),
        }
    }
    ctx.indentation -= 2;
    let remaining = entries.len() - shown;
    if remaining > 0 {
        output.push(smelt_inspect_more(remaining));
    }
// @smelt:if container_classes
    for (key, value) in /*@if symbol*/&smelt_symbols_last(/*@end*/instance.properties/*@if symbol*/)/*@end*/ {
        ctx.indentation += 2;
        let text = value.smelt_inspect(ctx, depth);
        ctx.indentation -= 2;
        output.push(format!("{}: {text}", smelt_inspect_key(key)));
    }
// @smelt:end
    let reference = ctx.close(identity);
    smelt_inspect_reduce(ctx, output, &reference, &open, "}", depth, None, false)
}

impl SmeltInspect for f64 {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { ctx.number(*self) }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { smelt_console_number(*self) }
// @smelt:end
    fn smelt_inspect_is_number(&self) -> bool { true }
    fn smelt_inspect_is_hole(&self) -> bool { smelt_is_number_hole(*self) }
}

// @smelt:if int32_values
impl SmeltInspect for i32 {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { ctx.number(f64::from(*self)) }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { smelt_console_number(f64::from(*self)) }
// @smelt:end
    fn smelt_inspect_is_number(&self) -> bool { true }
}

// @smelt:end
impl SmeltInspect for i64 {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { ctx.number(*self as f64) }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { smelt_console_number(*self as f64) }
// @smelt:end
    fn smelt_inspect_is_number(&self) -> bool { true }
}

impl SmeltInspect for bool {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { if ctx.style == SmeltInspectStyle::Number { u8::from(*self).to_string() } else { self.to_string() } }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { self.to_string() }
// @smelt:end
}

// @smelt:if js_string
impl SmeltInspect for String {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { match ctx.style { SmeltInspectStyle::Text | SmeltInspectStyle::Number => self.clone(), SmeltInspectStyle::Json => { let mut out = Self::new(); smelt_json_quote(JsString::from(self.as_str()), &mut out); out }, _ => smelt_inspect_string(ctx.indentation, JsString::from(self.as_str())) } }
// @smelt:else
//=     fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { smelt_inspect_string(ctx.indentation, JsString::from(self.as_str())) }
// @smelt:end
    fn smelt_console_text(&self) -> String { self.clone() }
}

impl SmeltInspect for JsString {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { match ctx.style { SmeltInspectStyle::Text | SmeltInspectStyle::Number => self.to_string_lossy(), SmeltInspectStyle::Json => { let mut out = String::new(); smelt_json_quote(self, &mut out); out }, _ => smelt_inspect_string(ctx.indentation, self) } }
// @smelt:else
//=     fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { smelt_inspect_string(ctx.indentation, self) }
// @smelt:end
    fn smelt_console_text(&self) -> String { self.to_string_lossy() }
}
// @smelt:end

//~ Rust `()` is a value typed exactly `undefined` (or `void`); a bare `null`
//~ is `JsNull`.
impl SmeltInspect for () {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { ctx.absent("undefined", depth) }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { "undefined".to_owned() }
// @smelt:end
}

// @smelt:if js_null
impl SmeltInspect for JsNull {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { ctx.absent("null", depth) }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { "null".to_owned() }
// @smelt:end
}
// @smelt:end

impl<T: SmeltInspect> SmeltInspect for Option<T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
// @smelt:if inspect_styles
        match self { Some(value) => value.smelt_inspect(ctx, depth), None => ctx.absent("undefined", depth) }
// @smelt:else
//=         match self { Some(value) => value.smelt_inspect(ctx, depth), None => "undefined".to_owned() }
// @smelt:end
    }
    fn smelt_inspect_is_number(&self) -> bool { self.as_ref().is_some_and(SmeltInspect::smelt_inspect_is_number) }
    fn smelt_console_text(&self) -> String {
        match self { Some(value) => value.smelt_console_text(), None => "undefined".to_owned() }
    }
}

//~ A tuple is a JavaScript array.
macro_rules! smelt_inspect_tuple {
    ($($name:ident $index:tt),+) => {
        impl<$($name: SmeltInspect),+> SmeltInspect for ($($name,)+) {
            fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
                let entries: &[&dyn SmeltInspect] = &[$(&self.$index),+];
                smelt_inspect_array(ctx, depth, None, entries)
            }
        }
    };
}
smelt_inspect_tuple!(A 0);
smelt_inspect_tuple!(A 0, B 1);
smelt_inspect_tuple!(A 0, B 1, C 2);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10);
smelt_inspect_tuple!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11);
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltList when smelt_list

impl<T: SmeltInspect> SmeltInspect for SmeltList<T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { smelt_inspect_list_with(self, ctx, depth, &T::smelt_inspect) }
}

/// A typed array, each element drawn by `inspect`.
fn smelt_inspect_list_with<T: SmeltInspect>(list: &SmeltList<T>, ctx: &mut SmeltInspectContext, depth: usize, inspect: SmeltInspector<'_, T>) -> String {
    let values = list.borrow();
    let elements = values.iter().map(|value| SmeltInspectWith { value, inspect }).collect::<Vec<_>>();
// @smelt:if inspect_styles
    if ctx.style.converts() { return smelt_convert_array(ctx, Some(list.id()), &elements.iter().map(|value| value as &dyn SmeltInspect).collect::<Vec<_>>()); }
// @smelt:end
    //~ Named properties written through an erased view (`(list as any).x = 1`) follow the elements.
    /*@if unknown*/let named = smelt_array_named_properties(list.id()); let keyed = named.iter().map(|(key, value)| SmeltInspectKeyed { key, value }).collect::<Vec<_>>();/*@end*/
    let entries = elements.iter().map(|value| value as &dyn SmeltInspect)/*@if unknown*/.chain(keyed.iter().map(|entry| entry as &dyn SmeltInspect))/*@end*/.collect::<Vec<_>>();
    smelt_inspect_array(ctx, depth, Some(list.id()), &entries)
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltPrimSet when prim_set

impl<T: SmeltInspect> SmeltInspect for SmeltPrimSet<T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { smelt_inspect_prim_set_with(self, ctx, depth, &T::smelt_inspect) }
}

/// A primitive `Set`, each member drawn by `inspect`.
fn smelt_inspect_prim_set_with<T: SmeltInspect>(set: &SmeltPrimSet<T>, ctx: &mut SmeltInspectContext, depth: usize, inspect: SmeltInspector<'_, T>) -> String {
    /*@if live_containers*/if let Some(seen) = set.seen_set() { let mut held = seen.members.iter().collect::<SmeltJsSet<_>>(); held.id = set.id; return smelt_inspect_set_with(&held, ctx, depth, &SmeltUnknown::smelt_inspect); } /*@end*/
    let store = set.store.borrow();
    let members = store.entries.iter().map(|value| SmeltInspectWith { value, inspect }).collect::<Vec<_>>();
    let entries = members.iter().map(|value| (value as &dyn SmeltInspect, None)).collect::<Vec<_>>();
    smelt_inspect_collection(ctx, depth, None, "Set", &entries)
}
// @smelt:item-end

// @smelt:item smelt_inspect_map_instance when container_classes
/// The instance of a class extending `Map`, whose contents are `map`.
fn smelt_inspect_map_instance<K: SmeltInspect + SmeltKey + Clone, V: SmeltInspect + Clone>(map: &SmeltJsMap<K, V>, instance: &SmeltInspectedInstance<'_>, ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, inspect_key: SmeltInspector<'_, K>, inspect_value: SmeltInspector<'_, V>) -> String {
    /*@if live_containers*/if let Some(seen) = map.seen_dict() { let mut held = seen.entries.iter().collect::<SmeltJsMap<_, _>>(); held.id = map.id; return smelt_inspect_map_instance(&held, instance, ctx, depth, identity, &SmeltUnknown::smelt_inspect, &SmeltUnknown::smelt_inspect); } /*@end*/
    let pairs = map.iter().collect::<Vec<_>>();
    let drawn = pairs.iter().map(|(key, value)| (SmeltInspectWith { value: key, inspect: inspect_key }, SmeltInspectWith { value, inspect: inspect_value })).collect::<Vec<_>>();
    let entries = drawn.iter().map(|(key, value)| (key as &dyn SmeltInspect, Some(value as &dyn SmeltInspect))).collect::<Vec<_>>();
    smelt_inspect_contents(ctx, depth, identity, instance, &entries)
}

/// The instance of a class extending `Set`, whose contents are `set`.
fn smelt_inspect_set_instance<T: SmeltInspect + Clone + IntoSmeltUnknown>(set: &SmeltJsSet<T>, instance: &SmeltInspectedInstance<'_>, ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, inspect: SmeltInspector<'_, T>) -> String {
    /*@if live_containers*/if let Some(seen) = set.seen_set() { let mut held = seen.members.iter().collect::<SmeltJsSet<_>>(); held.id = set.id; return smelt_inspect_set_instance(&held, instance, ctx, depth, identity, &SmeltUnknown::smelt_inspect); } /*@end*/
    let members = set.into_iter().collect::<Vec<_>>();
    let drawn = members.iter().map(|value| SmeltInspectWith { value, inspect }).collect::<Vec<_>>();
    let entries = drawn.iter().map(|value| (value as &dyn SmeltInspect, None)).collect::<Vec<_>>();
    smelt_inspect_contents(ctx, depth, identity, instance, &entries)
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltAccessor when accessors
/// `formatProperty`: a getter is named and not run; a plain value is drawn.
impl<T: SmeltInspect> SmeltAccessor<T> {
    fn smelt_inspect_with(&self, ctx: &mut SmeltInspectContext, depth: usize, inspect: SmeltInspector<'_, T>) -> String {
// @smelt:if inspect_styles
        //~ A conversion reads the property.
        if let (true, Self::Getter(getter, _) | Self::Property(getter, _)) = (ctx.style.converts(), self) { return inspect(&getter(), ctx, depth); }
// @smelt:end
        match self {
            Self::Value(value) | Self::Absent(value) => inspect(value, ctx, depth),
            Self::Getter(..) => "[Getter]".to_owned(),
            Self::Property(..) => "[Getter/Setter]".to_owned(),
        }
    }
}

impl<T: SmeltInspect> SmeltInspect for SmeltAccessor<T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { self.smelt_inspect_with(ctx, depth, &T::smelt_inspect) }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_BigInt when bigint

impl SmeltInspect for ::num_bigint::BigInt {
// @smelt:if inspect_styles
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String { match ctx.style { SmeltInspectStyle::Json => smelt_json_bigint(), style if style.converts() => format!("{self}"), _ => format!("{self}n") } }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { format!("{self}n") }
// @smelt:end
    fn smelt_inspect_is_number(&self) -> bool { true }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltDate when date

/// A date prints as its ISO text.
impl SmeltInspect for SmeltDate {
// @smelt:if inspect_styles
    //~ `Number(date)` is its time value. The text a date converts to reads as no
    //~ number, which `%i` and `%f` ask of it, and nothing else asks for it here.
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
        match ctx.style {
            SmeltInspectStyle::Json if self.get_time().is_nan() => "null".to_owned(),
            SmeltInspectStyle::Json => format!("\"{}\"", self.to_iso_string()),
            SmeltInspectStyle::Number if depth == 0 => smelt_number_to_string(self.get_time()),
            SmeltInspectStyle::Text | SmeltInspectStyle::Number => "Invalid Date".to_owned(),
            _ => self.to_iso_string(),
        }
    }
// @smelt:else
//=     fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { self.to_iso_string() }
// @smelt:end
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltBlob when blob & js_string

/// A blob prints as Node prints it, `Blob { size: 3, type: '' }`, and a file with
/// its `name` and `lastModified`.
impl SmeltInspect for SmeltBlob {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
        let class = if self.is_file() { "File" } else { "Blob" };
// @smelt:if inspect_styles
        if ctx.style.converts() { return if ctx.style == SmeltInspectStyle::Json { "{}".to_owned() } else { format!("[object {class}]") }; }
// @smelt:end
        if depth > ctx.deepest() { return format!("[{class}]"); }
        if ctx.deepest() == 0 { return format!("{class} [Object]"); }
        let (size, kind, name, modified) = (self.size(), self.blob_type(), self.file_name(), self.last_modified());
        let mut entries: Vec<(&str, &dyn SmeltInspect)> = vec![("size", &size), ("type", &kind)];
        if self.is_file() { entries.push(("name", &name)); entries.push(("lastModified", &modified)); }
        smelt_inspect_listed(ctx, class, "", &entries)
    }
}
// @smelt:item-end

// @smelt:item smelt_inspect_listed when listed_host

/// A host object of class `class` that lists `entries` for the console.
//~ `holder` names the object that holds them where Node measures a line with its
//~ name and then leaves the name out.
//~ Node inspects the listed properties on their own, from the first column and at
//~ the depth of the whole, and puts the class name before the text.
fn smelt_inspect_listed(ctx: &mut SmeltInspectContext, class: &str, holder: &str, entries: &[(&str, &dyn SmeltInspect)]) -> String {
// @smelt:if inspect_styles
    match ctx.style {
        SmeltInspectStyle::Json => return "{}".to_owned(),
        SmeltInspectStyle::Number => return "NaN".to_owned(),
        SmeltInspectStyle::Text => return format!("[object {class}]"),
        SmeltInspectStyle::Console | SmeltInspectStyle::Shallow | SmeltInspectStyle::Hidden => {}
    }
// @smelt:end
    let (indentation, current) = (::std::mem::take(&mut ctx.indentation), ctx.current_depth);
    let listed = smelt_inspect_object(ctx, 0, None, holder, entries);
    (ctx.indentation, ctx.current_depth) = (indentation, current);
    format!("{class} {}", listed[holder.len()..].trim_start().replace('\n', &format!("\n{}", " ".repeat(indentation))))
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltHeaders when headers

/// `Headers { 'X-Id': '1, 2' }`, each name as it was written.
impl SmeltInspect for SmeltHeaders {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String {
        let listed = self.entries_as_written();
        let entries = listed.iter().map(|(name, value)| (name.as_str(), value as &dyn SmeltInspect)).collect::<Vec<_>>();
        smelt_inspect_listed(ctx, "Headers", "", &entries)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltUrlSearchParams when url_search_params

/// `URLSearchParams { 'a' => '1' }`, one pair a line where the line is long.
impl SmeltInspect for SmeltUrlSearchParams {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
// @smelt:if inspect_styles
        match ctx.style {
            SmeltInspectStyle::Json => return "{}".to_owned(),
            SmeltInspectStyle::Number => return "NaN".to_owned(),
            SmeltInspectStyle::Text | SmeltInspectStyle::Shallow => return self.to_text(),
            SmeltInspectStyle::Console | SmeltInspectStyle::Hidden => {}
        }
// @smelt:end
        if depth > ctx.deepest() { return "[Object]".to_owned(); }
        let indentation = ::std::mem::take(&mut ctx.indentation);
        let pairs = self.entries_in_order().iter().map(|(name, value)| format!("{} => {}", name.smelt_inspect(ctx, 0), value.smelt_inspect(ctx, 0))).collect::<Vec<_>>();
        ctx.indentation = indentation;
        if pairs.is_empty() { return "URLSearchParams {}".to_owned(); }
        let line = pairs.join(", ");
        if smelt_inspect_len(&line) > 80 { return format!("URLSearchParams {{\n  {} }}", pairs.join(",\n  ")).replace('\n', &format!("\n{}", " ".repeat(indentation))); }
        format!("URLSearchParams {{ {line} }}")
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltFormData when form_data

/// The entries of one name in a form.
struct SmeltInspectFormField(Vec<SmeltFormDataValue>);

impl SmeltInspect for SmeltFormDataValue {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { match self { Self::Text(text) => text.smelt_inspect(ctx, depth), Self::File(file) => file.smelt_inspect(ctx, depth) } }
}

impl SmeltInspect for SmeltInspectFormField {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
        if let [only] = &*self.0 { return only.smelt_inspect(ctx, depth); }
        smelt_inspect_array(ctx, depth, None, &self.0.iter().map(|value| value as &dyn SmeltInspect).collect::<Vec<_>>())
    }
}

/// `FormData { a: [ '1', '2' ], b: 'x' }`: the values of each name together.
impl SmeltInspect for SmeltFormData {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String {
        let mut fields: Vec<(String, SmeltInspectFormField)> = Vec::new();
        for (name, value) in self.entries_in_order() {
            match fields.iter_mut().find(|(known, _)| *known == name) {
                //~ Node takes an empty text alone for no value yet.
                Some((_, field)) if matches!(&*field.0, [SmeltFormDataValue::Text(text)] if text.is_empty()) => field.0 = vec![value],
                Some((_, field)) => field.0.push(value),
                None => fields.push((name, SmeltInspectFormField(vec![value]))),
            }
        }
        //~ The names are an object's keys, whose indices come first.
        fields.sort_by_key(|(name, _)| name.parse::<u32>().ok().filter(|index| *index < u32::MAX && index.to_string() == *name).map_or((true, 0), |index| (false, index)));
        smelt_inspect_listed(ctx, "FormData", "[Object: null prototype]", &fields.iter().map(|(name, field)| (name.as_str(), field as &dyn SmeltInspect)).collect::<Vec<_>>())
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltBody when body

impl SmeltInspect for SmeltBody {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String {
        if self.is_empty() { return "null".to_owned(); }
        let state = if self.locked() { "closed" } else { "readable" }.to_owned();
        smelt_inspect_listed(ctx, "ReadableStream", "", &[("locked", &self.locked()), ("state", &state), ("supportsBYOB", &true)])
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltResponse when response

impl SmeltInspect for SmeltResponse {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String {
        smelt_inspect_listed(ctx, "Response", "", &[
            ("status", &self.status()), ("statusText", &self.status_text()), ("headers", &self.headers()), ("body", &self.body()), ("bodyUsed", &self.body_used()),
            ("ok", &self.ok()), ("redirected", &self.redirected()), ("type", &self.kind()), ("url", &self.url()),
        ])
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltRequest when request

/// The `AbortSignal` of a request.
struct SmeltInspectSignal(bool);

impl SmeltInspect for SmeltInspectSignal {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { if depth > ctx.deepest() { return "[AbortSignal]".to_owned(); } format!("AbortSignal {{ aborted: {} }}", self.0) }
}

impl SmeltInspect for SmeltRequest {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, _depth: usize) -> String {
        smelt_inspect_listed(ctx, "Request", "", &[
            ("method", &self.method()), ("url", &self.url()), ("headers", &self.headers()), ("destination", &String::new()), ("referrer", &self.referrer()),
            ("referrerPolicy", &self.referrer_policy()), ("mode", &self.mode()), ("credentials", &self.credentials()), ("cache", &self.cache()), ("redirect", &self.redirect()),
            ("integrity", &self.integrity()), ("keepalive", &self.keepalive()), ("isReloadNavigation", &false), ("isHistoryNavigation", &false), ("signal", &SmeltInspectSignal(self.is_aborted())),
        ])
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltRecord when record & js_string

impl<V: SmeltInspect + Clone> SmeltInspect for SmeltRecord<JsString, V> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { smelt_inspect_record_with(self, ctx, depth, &V::smelt_inspect) }
}

/// A string-keyed record, each value drawn by `inspect`.
fn smelt_inspect_record_with<V: SmeltInspect + Clone>(record: &SmeltRecord<JsString, V>, ctx: &mut SmeltInspectContext, depth: usize, inspect: SmeltInspector<'_, V>) -> String {
    //~ A view of a record of more types is drawn as the object it is.
// @smelt:if record_views & unknown
    if let Some(object) = record.store.seen.get().and_then(|seen| seen.seen_shown()) { return SmeltUnknown::Object(object).smelt_inspect(ctx, depth); }
// @smelt:end
// @smelt:if mixed_entries
    if let Some(object) = record.smelt_viewed() { return object.smelt_inspect(ctx, depth); }
// @smelt:end
// @smelt:if strays
    //~ A value a view left in the object is drawn as the value it is.
    let pairs = record.smelt_carried().filter(|(key, _)| smelt_is_shown_key(key)/*@if define_properties*/ && !smelt_is_hidden_property(record.id, key.as_js_str())/*@end*/).collect::<Vec<_>>();
    let key_texts = pairs.iter().map(|(key, _)| key.to_string_lossy()).collect::<Vec<_>>();
    let values = pairs.iter().map(|(_, seen)| match seen { Ok(value) => Ok(SmeltInspectWith { value, inspect }), Err(value) => Err(value) }).collect::<Vec<_>>();
    let entries = values.iter().zip(&key_texts).map(|(seen, key)| (key.as_str(), match seen { Ok(value) => value as &dyn SmeltInspect, Err(value) => *value as &dyn SmeltInspect })).collect::<Vec<_>>();
// @smelt:else
//=     let pairs = record.iter().filter(|(key, _)| smelt_is_shown_key(key)/*@if define_properties*/ && !smelt_is_hidden_property(record.id, key.as_js_str())/*@end*/).collect::<Vec<_>>();
//=     let key_texts = pairs.iter().map(|(key, _)| key.to_string_lossy()).collect::<Vec<_>>();
//=     let values = pairs.iter().map(|(_, value)| SmeltInspectWith { value, inspect }).collect::<Vec<_>>();
//=     let entries = values.iter().zip(&key_texts).map(|(value, key)| (key.as_str(), value as &dyn SmeltInspect)).collect::<Vec<_>>();
// @smelt:end
    smelt_inspect_object(ctx, depth, Some(record.id), "", &entries)
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_functions when function_names
/// `[Function: name]`, or `[AsyncFunction: name]` and so on, by what the
/// creation of `function` registered.
fn smelt_function_text<F: ?Sized>(function: &F) -> String {
    let name = smelt_typed_function_name(function);
    let key = ::std::ptr::from_ref(function).cast::<()>() as usize;
    let kind = SMELT_CALLABLES.with(|table| table.borrow().get(key).and_then(|meta| meta.identity.as_ref()).and_then(|identity| identity.0.kind.get())).unwrap_or("Function");
    if name.is_empty() { format!("[{kind} (anonymous)]") } else { format!("[{kind}: {name}]") }
}

/// A function value, whatever its signature.
impl<F: ?Sized> SmeltInspect for ::std::rc::Rc<F> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
// @smelt:if unknown
        //~ One with properties of its own is an object that can be called.
        if let Some(object) = smelt_lookup_callable_object(self) { return object.smelt_inspect(ctx, depth); }
// @smelt:end
// @smelt:if inspect_styles
        match ctx.style {
            SmeltInspectStyle::Json => return String::new(),
            SmeltInspectStyle::Number => return "NaN".to_owned(),
            SmeltInspectStyle::Text => return "function () { [native code] }".to_owned(),
            SmeltInspectStyle::Console | SmeltInspectStyle::Shallow | SmeltInspectStyle::Hidden => {}
        }
// @smelt:end
        let _ = (ctx, depth);
        smelt_function_text(&**self)
    }
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_erased_containers when unknown

impl<K: SmeltInspect + SmeltKey + Clone, V: SmeltInspect + Clone> SmeltInspect for SmeltJsMap<K, V> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { smelt_inspect_map_with(self, ctx, depth, &K::smelt_inspect, &V::smelt_inspect) }
}

/// A `Map`, each key and value drawn by `inspect_key`/`inspect_value`; one that is of
/// another type is drawn as what it is.
fn smelt_inspect_map_with<K: SmeltInspect + SmeltKey + Clone, V: SmeltInspect + Clone>(map: &SmeltJsMap<K, V>, ctx: &mut SmeltInspectContext, depth: usize, inspect_key: SmeltInspector<'_, K>, inspect_value: SmeltInspector<'_, V>) -> String {
    if map.is_weak() { return smelt_inspect_held(ctx, depth, None, "WeakMap", "<items unknown>", None); }
    /*@if live_containers*/if let Some(seen) = map.seen_dict() { let mut held = seen.entries.iter().collect::<SmeltJsMap<_, _>>(); held.id = map.id; return smelt_inspect_map_with(&held, ctx, depth, &SmeltUnknown::smelt_inspect, &SmeltUnknown::smelt_inspect); } /*@end*/
    let pairs = map.iter().collect::<Vec<_>>();
    let drawn = pairs.iter().map(|(key, value)| (SmeltInspectWith { value: key, inspect: inspect_key }, SmeltInspectWith { value, inspect: inspect_value })).collect::<Vec<_>>();
    let entries = drawn.iter().map(|(key, value)| (key as &dyn SmeltInspect, Some(value as &dyn SmeltInspect))).collect::<Vec<_>>();
    smelt_inspect_collection(ctx, depth, Some(map.id), "Map", &entries)
}

impl<T: SmeltInspect + Clone> SmeltInspect for SmeltJsSet<T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { smelt_inspect_set_with(self, ctx, depth, &T::smelt_inspect) }
}

/// A `Set` of non-primitives, each member drawn by `inspect`.
fn smelt_inspect_set_with<T: SmeltInspect + Clone>(set: &SmeltJsSet<T>, ctx: &mut SmeltInspectContext, depth: usize, inspect: SmeltInspector<'_, T>) -> String {
    if set.is_weak() { return smelt_inspect_held(ctx, depth, None, "WeakSet", "<items unknown>", None); }
    /*@if live_containers*/if let Some(seen) = set.seen_set() { let mut held = seen.members.iter().collect::<SmeltJsSet<_>>(); held.id = set.id; return smelt_inspect_set_with(&held, ctx, depth, &SmeltUnknown::smelt_inspect); } /*@end*/
    let members = set.into_iter().collect::<Vec<_>>();
    let drawn = members.iter().map(|value| SmeltInspectWith { value, inspect }).collect::<Vec<_>>();
    let entries = drawn.iter().map(|value| (value as &dyn SmeltInspect, None)).collect::<Vec<_>>();
    smelt_inspect_collection(ctx, depth, Some(set.id), "Set", &entries)
}

/// One `key: value` entry of an array's own named properties.
struct SmeltInspectKeyed<'a> {
    /// The property name.
    key: &'a str,
    /// The property value.
    value: &'a SmeltUnknown,
}

impl SmeltInspect for SmeltInspectKeyed<'_> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
        format!("{}: {}", smelt_inspect_key(self.key), self.value.smelt_inspect(ctx, depth))
    }
}

impl SmeltInspect for SmeltUnknown {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
// @smelt:if console_format_object
        if let Some(text) = smelt_convert_erased(self, ctx, depth) { return text; }
// @smelt:end
        /*@if function_names*/if let Self::Function(function) = self { return smelt_function_text(&**function); }/*@end*/
        match self {
            Self::Null => "null".to_owned(),
            Self::Undefined => "undefined".to_owned(),
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => smelt_console_number(*value),
// @smelt:if bigint
            Self::BigInt(value) => format!("{value}n"),
// @smelt:end
// @smelt:if py_value
            Self::Python(value) => value.py_repr(),
// @smelt:end
            Self::String(value) => smelt_inspect_string(ctx.indentation, value),
            Self::Array(array) => {
                //~ An array's own named properties (a match's `index`, `input`,
                //~ `groups`, or `arr.extra = 1`) follow its elements as `key: value`.
                let named = smelt_array_named_properties(array.id());
                let values = array.clone().into_vec();
                let keyed = named.iter().map(|(key, value)| SmeltInspectKeyed { key, value }).collect::<Vec<_>>();
                let entries = values.iter().map(|value| value as &dyn SmeltInspect).chain(keyed.iter().map(|entry| entry as &dyn SmeltInspect)).collect::<Vec<_>>();
                smelt_inspect_array(ctx, depth, Some(array.id()), &entries)
            }
            //~ An accessor marker (an object literal's `get`/`set`) is only ever
            //~ stored as a property, which Node shows by kind without running it.
            Self::Object(object) if smelt_is_accessor(object) => match (object.contains_key("__smelt_get"), object.contains_key("__smelt_setter")) { (true, true) => "[Getter/Setter]", (true, false) => "[Getter]", _ => "[Setter]" }.to_owned(),
// @smelt:if date
            Self::Object(object) if object.contains_key("__smelt_date") => SmeltDate::smelt_from_unknown(self.clone()).to_iso_string(),
// @smelt:end
// @smelt:if blob
            Self::Object(object) if object.contains_key("__smelt_blob") => SmeltBlob::smelt_from_unknown(self.clone()).smelt_inspect(ctx, depth),
// @smelt:end
// @smelt:if headers
            Self::Object(object) if object.contains_key("__smelt_headers") => SmeltHeaders::smelt_from_unknown(self.clone()).smelt_inspect(ctx, depth),
// @smelt:end
// @smelt:if url_search_params
            Self::Object(object) if object.contains_key("__smelt_urlsearchparams") => SmeltUrlSearchParams::smelt_from_unknown(self.clone()).smelt_inspect(ctx, depth),
// @smelt:end
// @smelt:if form_data
            Self::Object(object) if object.contains_key("__smelt_formdata") => SmeltFormData::smelt_from_unknown(self.clone()).smelt_inspect(ctx, depth),
// @smelt:end
// @smelt:if body
            Self::Object(object) if matches!(object.get("__smelt_class"), Some(Self::String(class)) if class == "ReadableStream") => SmeltBody::smelt_from_unknown(self.clone()).smelt_inspect(ctx, depth),
// @smelt:end
// @smelt:if response
            Self::Object(object) if object.contains_key("__smelt_response") => SmeltResponse::smelt_from_unknown(self.clone()).smelt_inspect(ctx, depth),
// @smelt:end
// @smelt:if request
            Self::Object(object) if object.contains_key("__smelt_request") => SmeltRequest::smelt_from_unknown(self.clone()).smelt_inspect(ctx, depth),
// @smelt:end
            Self::Object(object) => {
                if let Some(text) = smelt_inspect_host(self, object, ctx, depth) { return text; }
                if object.contains_key("__smelt_error")/*@if inspect_styles*/ && !ctx.style.converts()/*@end*/ { return smelt_inspect_error(object, ctx, depth); }
                if object.contains_key("__smelt_abortsignal") { return smelt_inspect_object(ctx, depth, Some(object.id), "AbortSignal", &[("aborted", &object.get("aborted").unwrap_or(Self::Undefined) as &dyn SmeltInspect)]); }
                if object.contains_key("__smelt_abortcontroller") { return smelt_inspect_object(ctx, depth, Some(object.id), "AbortController", &[("signal", &object.get("signal").unwrap_or(Self::Undefined) as &dyn SmeltInspect)]); }
// @smelt:if class_value
                if let Some(text) = smelt_inspect_class(object, ctx, depth) { return text; }
// @smelt:end
                /*@if live_containers*/smelt_live_container_refresh(object);/*@end*/
                if let Some(text) = smelt_inspect_erased_collection(object, ctx, depth) { return text; }
                //~ A class instance prints as Node prints it, `Name { own: .. }`:
                //~ its class tag names the constructor, and its prototype
                //~ members (`__smelt_method:`/`__smelt_proto:` entries) are not
                //~ own properties. Any other internal marker (a host object, a
                //~ hidden field) or an own function keeps the opaque rendering, and so
                //~ does an iterator method, which the runtime gives its iterators.
                let constructor = match object.get("__smelt_class") { Some(Self::String(tag)) => tag.to_string(), _ => String::new() };
                /*@if shared_class_names*/let constructor = smelt_class_display_name(&constructor).to_owned();/*@end*/
                let pairs = object.iter()/*@if define_properties*/.filter(|(key, _)| !smelt_is_hidden_property(object.id, key.as_js_str()))/*@end*/.filter(|(key, _)| !key.eq_str("__smelt_call") && !(!constructor.is_empty() && (key.eq_str("__smelt_class") || key.eq_str_prefix("__smelt_method:") || key.eq_str_prefix("__smelt_proto:")))).collect::<Vec<_>>();
                /*@if class_tags*/let tag = smelt_class_tag(object);/*@end*/
                /*@if function_names*/let constructor = match object.get("__smelt_call") { Some(Self::Function(call)) => smelt_function_text(&*call), _ => constructor };/*@end*/
                /*@if function_names*/if pairs.is_empty() && constructor.starts_with('[') { return constructor; }/*@end*/
                if pairs.iter().any(|pair| !smelt_is_shown_key(&pair.0) || matches!(pair.1, Self::Function(_)) && (pair.0.eq_str("__smelt_symbol_iterator") || pair.0.eq_str("__smelt_symbol_async_iterator"))/*@if !function_names*/ || matches!(pair.1, Self::Function(_))/*@end*/) {
                    return self.to_string();
                }
                let key_texts = pairs.iter().map(|(key, _)| key.to_string_lossy()).collect::<Vec<_>>();
                let entries = pairs.iter().zip(&key_texts).map(|((_, value), key)| (key.as_str(), value as &dyn SmeltInspect)).collect::<Vec<_>>();
// @smelt:if container_classes
                if let Some(Self::Object(contents)) = object.get("__smelt_method:#contents") {
                    /*@if live_containers*/smelt_live_container_refresh(&contents);/*@end*/
                    let is_map = contents.contains_key("__smelt_map");
                    let Some(Self::Array(items)) = contents.get(if is_map { "__smelt_map" } else { "__smelt_set" }) else { return self.to_string() };
                    let held = items.iter().map(|item| match item { Self::Array(pair) if is_map => (pair.get(0).unwrap_or(Self::Undefined), pair.get(1)), member => (member, None) }).collect::<Vec<_>>();
                    let held = held.iter().map(|(key, value)| (key as &dyn SmeltInspect, value.as_ref().map(|value| value as &dyn SmeltInspect))).collect::<Vec<_>>();
                    return smelt_inspect_contents(ctx, depth, Some(object.id), &SmeltInspectedInstance { constructor: &constructor, tag: &tag, properties: &entries }, &held);
                }
// @smelt:end
                /*@if class_tags*/let constructor = smelt_inspect_prefix(&constructor, "", &tag);/*@end*/
                smelt_inspect_object(ctx, depth, Some(object.id), &constructor, &entries)
            }
            Self::Promise(promise) => smelt_inspect_promise(promise, ctx, depth),
            Self::Symbol(_) | Self::Function(_) => self.to_string(),
        }
    }
    fn smelt_inspect_is_number(&self) -> bool { matches!(self, Self::Number(_)/*@if bigint*/ | Self::BigInt(_)/*@end*/) }
    fn smelt_console_text(&self) -> String {
        match self {
            Self::String(value) => value.to_string(),
            _ => self.smelt_inspect(&mut SmeltInspectContext::default(), 0),
        }
    }
}
// @smelt:item-end

// @smelt:item smelt_inspect_held when unknown
/// An object that shows one entry without a key: `note`, then the value it holds.
fn smelt_inspect_held(ctx: &mut SmeltInspectContext, depth: usize, identity: Option<usize>, class: &str, note: &str, held: Option<&SmeltUnknown>) -> String {
    if let Some(circular) = ctx.circular_text(identity) { return circular; }
    if depth > ctx.deepest() { return format!("[{class}]"); }
    let depth = depth + 1;
    ctx.open(identity, depth);
    ctx.indentation += 2;
    let text = held.map_or_else(String::new, |value| value.smelt_inspect(ctx, depth));
    ctx.indentation -= 2;
    let reference = ctx.close(identity);
    smelt_inspect_reduce(ctx, vec![format!("{note}{text}")], &reference, &format!("{class} {{"), "}", depth, None, false)
}
// @smelt:item-end

// @smelt:item smelt_inspect_promise when unknown
/// A promise, with what it settled with.
fn smelt_inspect_promise(promise: &SmeltPromise, ctx: &mut SmeltInspectContext, depth: usize) -> String {
    match promise.smelt_settled() {
        None => smelt_inspect_held(ctx, depth, None, "Promise", "<pending>", None),
        Some(Ok(value)) => smelt_inspect_held(ctx, depth, Some(promise.id), "Promise", "", Some(&value)),
        Some(Err(reason)) => smelt_inspect_held(ctx, depth, Some(promise.id), "Promise", "<rejected> ", Some(&reason)),
    }
}
// @smelt:item-end

// @smelt:item smelt_inspect_host when unknown
/// A text drawn as it stands, and whether it is that of a number.
struct SmeltInspectText { text: String, number: bool }

impl SmeltInspect for SmeltInspectText {
    fn smelt_inspect(&self, _ctx: &mut SmeltInspectContext, _depth: usize) -> String { self.text.clone() }
    fn smelt_inspect_is_number(&self) -> bool { self.number }
}

/// The first `most` of `bytes` as Node lists them (`00 ff ... 2 more bytes`).
fn smelt_inspect_bytes(bytes: &[SmeltUnknown], most: usize) -> String {
    let shown = (0..bytes.len().min(most)).map(|index| format!("{:02x}", smelt_host_buffer_raw_byte(bytes, index))).collect::<Vec<_>>().join(" ");
    let hidden = bytes.len().saturating_sub(most);
    match hidden { 0 => shown, 1 => format!("{shown} ... 1 more byte"), _ => format!("{shown} ... {hidden} more bytes") }
}

/// An object of a library that shows other than its own properties: a regular
/// expression, a generator, bytes, a weak container, a URL. `None` for any other.
fn smelt_inspect_host(value: &SmeltUnknown, object: &SmeltObject, ctx: &mut SmeltInspectContext, depth: usize) -> Option<String> {
    let text = |name: &str| match object.get(name) { Some(SmeltUnknown::String(text)) => text.to_string_lossy(), _ => String::new() };
    /*@if url*/if object.contains_key("__smelt_url") { return Some(smelt_inspect_url(&SmeltUrl::smelt_from_unknown(value.clone()), ctx, depth)); }/*@end*/
    if object.contains_key("__smelt_regexp") { return Some(format!("/{}/{}", text("source"), text("flags"))); }
    if matches!(object.get("__smelt_method:__smelt_generator"), Some(SmeltUnknown::Bool(true))) {
        return Some(format!("Object [{}Generator] {{}}", if object.contains_key("__smelt_symbol_async_iterator") { "Async" } else { "" }));
    }
    if let Some(class) = [("__smelt_weakmap", "WeakMap"), ("__smelt_weakset", "WeakSet")].into_iter().find_map(|(marker, class)| object.contains_key(marker).then_some(class)) {
        return Some(smelt_inspect_held(ctx, depth, None, class, "<items unknown>", None));
    }
    let bytes = smelt_host_buffer_raw_bytes(value)?;
    let class = smelt_marker_constructor_class(object)?;
    if class == "Buffer" { return Some(format!("<Buffer {}>", smelt_inspect_bytes(&bytes, 50))); }
    let number = |value: f64| SmeltInspectText { text: smelt_console_number(value), number: true };
    let Some((kind, _)) = smelt_host_buffer_marker(object).and_then(smelt_host_buffer_element_kind) else {
        if depth > ctx.deepest() { return Some(format!("[{class}]")); }
        let (length, offset) = (object.get("byteLength").unwrap_or(SmeltUnknown::Undefined), object.get("byteOffset").unwrap_or(SmeltUnknown::Undefined));
        let (contents, storage) = (SmeltInspectText { text: format!("<{}>", smelt_inspect_bytes(&bytes, 100)), number: false }, object.get("buffer").unwrap_or(SmeltUnknown::Undefined));
        let entries: Vec<(String, &dyn SmeltInspect)> = if class == "DataView" { vec![("[byteLength]".to_owned(), &length), ("[byteOffset]".to_owned(), &offset), ("[buffer]".to_owned(), &storage)] } else { vec![("[Uint8Contents]".to_owned(), &contents), ("[byteLength]".to_owned(), &length)] };
        return Some(smelt_inspect_entries(ctx, depth, Some(object.id), &format!("{class} {{"), &entries));
    };
    //~ A 64-bit element is a bigint, which a number does not hold exactly.
    let wide = |index: usize| -> [u8; 8] { ::std::array::from_fn(|byte| smelt_host_buffer_raw_byte(&bytes, index * 8 + byte)) };
    let drawn = smelt_host_buffer_elements(value)?.iter().enumerate().map(|(index, element)| match kind {
        "bigint64" => SmeltInspectText { text: format!("{}n", i64::from_le_bytes(wide(index))), number: true },
        "biguint64" => SmeltInspectText { text: format!("{}n", u64::from_le_bytes(wide(index))), number: true },
        _ => number(smelt_unknown_to_number(element)),
    }).collect::<Vec<_>>();
    Some(smelt_inspect_items(ctx, depth, Some(object.id), class, &drawn.iter().map(|element| element as &dyn SmeltInspect).collect::<Vec<_>>()))
}
// @smelt:item-end

// @smelt:item smelt_inspect_url when url & unknown
/// A `URL`, by the parts its getters answer.
fn smelt_inspect_url(url: &SmeltUrl, ctx: &mut SmeltInspectContext, depth: usize) -> String {
    if depth > ctx.deepest() { return "URL {}".to_owned(); }
    smelt_inspect_listed(ctx, "URL", "", &[
        ("href", &url.href()), ("origin", &url.origin()), ("protocol", &url.protocol()), ("username", &url.username()), ("password", &url.password()), ("host", &url.host()), ("hostname", &url.hostname()),
        ("port", &url.port()), ("pathname", &url.pathname()), ("search", &url.search()), ("searchParams", &url.search_params()), ("hash", &url.hash()),
    ])
}
// @smelt:item-end

// @smelt:item smelt_inspect_erased_collection when unknown
/// A `Set` or a `Map` whose type is not known. `None` for any other object.
fn smelt_inspect_erased_collection(object: &SmeltObject, ctx: &mut SmeltInspectContext, depth: usize) -> Option<String> {
    if let Some(SmeltUnknown::Array(members)) = object.get("__smelt_set") {
        let members = members.iter().collect::<Vec<_>>();
        let entries = members.iter().map(|member| (member as &dyn SmeltInspect, None)).collect::<Vec<_>>();
        return Some(smelt_inspect_collection(ctx, depth, Some(object.id), "Set", &entries));
    }
    if let Some(SmeltUnknown::Array(items)) = object.get("__smelt_map") {
        let pairs = items.iter().filter_map(|item| match item { SmeltUnknown::Array(pair) => Some((pair.get(0).unwrap_or(SmeltUnknown::Undefined), pair.get(1).unwrap_or(SmeltUnknown::Undefined))), _ => None }).collect::<Vec<_>>();
        let entries = pairs.iter().map(|(key, value)| (key as &dyn SmeltInspect, Some(value as &dyn SmeltInspect))).collect::<Vec<_>>();
        return Some(smelt_inspect_collection(ctx, depth, Some(object.id), "Map", &entries));
    }
    None
}
// @smelt:item-end

// @smelt:item smelt_inspect_error when unknown
/// `formatError`: the `stack` of an error, with its class where the text names another,
/// then the properties it owns that the text does not show.
fn smelt_inspect_error(error: &SmeltObject, ctx: &mut SmeltInspectContext, depth: usize) -> String {
    if let Some(circular) = ctx.circular_text(Some(error.id)) { return circular; }
    let text = |name: &str| match smelt_get_object_field(error, name) { SmeltUnknown::String(text) => text.to_string_lossy(), _ => String::new() };
    let (name, message, written) = (text("name"), text("message"), text("stack"));
    let mut stack = if written.is_empty() { smelt_erased_to_js_string(&SmeltUnknown::Object(error.clone())).to_string_lossy() } else { written };
    let mut entries = Vec::new();
    for (key, value) in error.iter() {
        let key = key.to_string_lossy();
        if key != "stack" && smelt_is_for_in_object_key(error, &key) && !(key == "name" && stack.contains(&name)) { entries.push((smelt_inspect_key(&key), value)); }
    }
    for hidden in ["cause", "errors"] {
        if let Some(held) = error.get(hidden) && !entries.iter().any(|(key, _)| key == hidden) { entries.push((format!("[{hidden}]"), held)); }
    }
    let class = match error.get("__smelt_class").or_else(|| error.contains_key("__smelt_domexception").then(|| SmeltUnknown::String("DOMException".into()))).or_else(|| error.get("__smelt_error")) { Some(SmeltUnknown::String(class)) => class.to_string_lossy(), _ => "Error".to_owned() };
    /*@if shared_class_names*/let class = smelt_class_display_name(&class).to_owned();/*@end*/
    if name.ends_with("Error") && name != class && let Some(rest) = stack.strip_prefix(&name) && (rest.is_empty() || rest.starts_with([':', '\n'])) {
        stack = if class.contains(&name) { format!("{class}{rest}") } else { format!("{class} [{name}]{rest}") };
    }
    let after = stack.find(&message).map_or(0, |at| at + message.len());
    if !stack[after..].contains("\n    at") { stack = format!("[{stack}]"); }
    stack = stack.replace('\n', &format!("\n{}", " ".repeat(ctx.indentation)));
    if entries.is_empty() { return stack; }
    if depth > ctx.deepest() { return format!("[{class}]"); }
    let entries = entries.iter().map(|(key, value)| (key.clone(), value as &dyn SmeltInspect)).collect::<Vec<_>>();
    smelt_inspect_entries(ctx, depth, Some(error.id), &format!("{stack} {{"), &entries)
}
// @smelt:item-end

// @smelt:item smelt_inspect_class when class_value & unknown
/// A class as Node prints it, `[class Sub extends Base] { own: .. }`; `None` for any other
/// object.
fn smelt_inspect_class(object: &SmeltObject, ctx: &mut SmeltInspectContext, depth: usize) -> Option<String> {
    let Some(SmeltUnknown::String(covered)) = object.get("__smelt_class_value") else { return None };
    let covered = covered.to_string();
    let base = covered.split(',').next().and_then(smelt_program_class).unwrap_or_default();
    /*@if shared_class_names*/let base = smelt_class_display_name(base);/*@end*/
    let name = match object.get("name") { Some(SmeltUnknown::String(name)) if !name.is_empty() => name.to_string(), _ => "(anonymous)".to_owned() };
    let class = if base.is_empty() { format!("[class {name}]") } else { format!("[class {name} extends {base}]") };
    let own = smelt_object_dict_view(object).iter().filter(|(key, value)| !key.eq_str_prefix("__smelt") || smelt_is_shown_key(key) && !matches!(value, SmeltUnknown::Function(_))).collect::<Vec<_>>();
    if own.is_empty() { return Some(class); }
    let key_texts = own.iter().map(|(key, _)| key.to_string_lossy()).collect::<Vec<_>>();
    let entries = own.iter().zip(&key_texts).map(|((_, value), key)| (key.as_str(), value as &dyn SmeltInspect)).collect::<Vec<_>>();
    let text = smelt_inspect_object(ctx, depth, Some(object.id), &class, &entries);
    //~ Below the depth that is printed, a class is only what constructed it.
    Some(if text == format!("[{class}]") { "[Function]".to_owned() } else { text })
}
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltMatch when dep_regress & unknown
/// A regex match prints as Node prints the match array: its elements, then
/// `index`, `input` and `groups`, which its erasure carries.
impl SmeltInspect for SmeltMatch {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String {
        self.clone().into_smelt_unknown().smelt_inspect(ctx, depth)
    }
}
// @smelt:item-end

// @smelt:item smelt_convert_erased when console_format_object
impl<'a> SmeltFormatArg<'a> {
    fn of(value: &'a SmeltUnknown) -> Self {
        match value {
            SmeltUnknown::Undefined => Self::Undefined,
            SmeltUnknown::Null => Self::Null,
            SmeltUnknown::Bool(value) => Self::Bool(*value),
            SmeltUnknown::Number(value) => Self::Number(*value),
            SmeltUnknown::String(value) => Self::Text(value),
// @smelt:if bigint
            SmeltUnknown::BigInt(value) => Self::BigInt(value),
// @smelt:end
            _ => Self::Value(value),
        }
    }
}

/// An argument no walk draws at its own type: it is erased where it is drawn.
#[allow(dead_code)]
struct SmeltInspectErased<'a, T> { value: &'a T, erase: fn(&T) -> SmeltUnknown }

impl<T> SmeltInspect for SmeltInspectErased<'_, T> {
    fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { (self.erase)(self.value).smelt_inspect(ctx, depth) }
    fn smelt_console_text(&self) -> String { (self.erase)(self.value).smelt_console_text() }
}

/// The text of an erased value where it is converted, not drawn.
fn smelt_convert_erased(value: &SmeltUnknown, ctx: &mut SmeltInspectContext, depth: usize) -> Option<String> {
    let converts_itself = match value {
        SmeltUnknown::Object(object) => ["toString", "__smelt_proto:toString", "__smelt_method:toString", "__smelt_symbol_to_primitive", "__smelt_method:__smelt_symbol_to_primitive"].iter().any(|name| object.contains_key(*name)),
        value => !matches!(value, SmeltUnknown::Array(_)),
    };
    Some(match ctx.style {
        SmeltInspectStyle::Json => smelt_erased_json(value, ctx),
        SmeltInspectStyle::Text | SmeltInspectStyle::Number if depth > 0 && matches!(value, SmeltUnknown::Undefined | SmeltUnknown::Null) => String::new(),
        SmeltInspectStyle::Number if matches!(value, SmeltUnknown::Symbol(_)) => "NaN".to_owned(),
        /*@if bigint*/SmeltInspectStyle::Number if let SmeltUnknown::BigInt(value) = value => format!("{value}{}", if depth == 0 { "n" } else { "" }),/*@end*/
        SmeltInspectStyle::Number if !matches!(value, SmeltUnknown::Array(_)) => smelt_number_to_string(smelt_unknown_to_number(value)),
        SmeltInspectStyle::Text | SmeltInspectStyle::Number => smelt_erased_to_js_string(value).to_string_lossy(),
        SmeltInspectStyle::Shallow if depth == 0 && converts_itself => smelt_erased_to_js_string(value).to_string_lossy(),
        _ => return None,
    })
}

/// The JSON of an erased value, empty for one without a JSON text.
fn smelt_erased_json(value: &SmeltUnknown, ctx: &mut SmeltInspectContext) -> String {
    let value = smelt_resolve_accessor(value.clone(), || SmeltUnknown::Undefined);
    let answer = if ctx.answered { value } else { smelt_json_property(&SmeltJsonReplacer::None, &SmeltUnknown::Undefined, SmeltJsonKey::Name(&ctx.key), value) };
    match &answer {
        SmeltUnknown::Undefined | SmeltUnknown::Function(_) | SmeltUnknown::Symbol(_) => return String::new(),
        SmeltUnknown::Object(object) if object.contains_key("__smelt_call") => return String::new(),
        _ => {}
    }
    let mut out = String::new();
    match smelt_json_write(&answer, &SmeltJsonReplacer::None, &mut Vec::new(), &mut out) {
        Ok(()) => out,
        Err(SMELT_JSON_CIRCULAR) => { ctx.circular.push(0); String::new() }
        Err(message) => smelt_panic_throw(smelt_prototype_type_error(message.to_owned())),
    }
}
// @smelt:item-end
