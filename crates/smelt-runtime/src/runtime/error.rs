// `SmeltError`: a value of the type `Error`, or of another error class of the language.
//
// The type says what the declaration promises: a `name` and a `message` that are
// text, a `stack` that is text or absent, and a `cause` that may be anything. Which
// error class the value is, and what else it holds, belongs to the value.
//
// It is a handle on the one object an error is everywhere else: what `throw` carries,
// what a `catch` binds, what an instance of `class HttpError extends Error` is seen
// as. So `===`, `instanceof` and a property written on either side agree, and only
// this file knows how the object keeps its properties.

// @smelt:item smelt_error_stack when error_stack
/// What the `stack` of an error says: its name and message, then where it was made,
/// which a compiled program does not know.
fn smelt_error_stack(name: &JsString, message: &JsString) -> JsString {
    let colon = if name.is_empty() || message.is_empty() { "" } else { ": " };
    JsString::from(format!("{name}{colon}{message}\n    at <anonymous>"))
}
// @smelt:item-end

// @smelt:item smelt_error_object when unknown
//~ A `null` `stack` is one nobody has read: V8 writes the text at the first read, from
//~ the name and the message the error has then.
/// The object of `new TypeError(message)`, with what an error owns when it is given nothing more.
fn smelt_error_object(class: impl Into<JsString>, message: impl Into<JsString>) -> SmeltUnknown { SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String(class.into())), ("message".to_owned(), SmeltUnknown::String(message.into())), ("stack".to_owned(), SmeltUnknown::Null)]))) }
/// The object of `new DOMException(message, name)`.
fn smelt_dom_exception(name: impl Into<JsString>, message: impl Into<JsString>) -> SmeltUnknown { let made = smelt_error_object(name, message); if let SmeltUnknown::Object(object) = &made { object.insert("__smelt_domexception".to_owned(), SmeltUnknown::Bool(true)); } made }
/// The `code` of a `DOMException`, its getter on the prototype: the number its name has in
/// WebIDL's table of legacy codes, 0 without one.
fn smelt_dom_exception_code(error: &SmeltObject) -> Option<SmeltUnknown> {
    if !error.contains_key("__smelt_domexception") { return None; }
    let name = smelt_erased_to_js_string(&smelt_get_object_field(error, "name")).to_string_lossy();
    let named = [(1, "IndexSizeError"), (3, "HierarchyRequestError"), (4, "WrongDocumentError"), (5, "InvalidCharacterError"), (7, "NoModificationAllowedError"), (8, "NotFoundError"), (9, "NotSupportedError"), (10, "InUseAttributeError"), (11, "InvalidStateError"), (12, "SyntaxError"), (13, "InvalidModificationError"), (14, "NamespaceError"), (15, "InvalidAccessError"), (17, "TypeMismatchError"), (18, "SecurityError"), (19, "NetworkError"), (20, "AbortError"), (21, "URLMismatchError"), (22, "QuotaExceededError"), (23, "TimeoutError"), (24, "InvalidNodeTypeError"), (25, "DataCloneError")];
    Some(SmeltUnknown::Number(f64::from(named.iter().find(|(_, known)| *known == name).map_or(0, |(code, _)| *code))))
}
/// Whether `key` is the `stack` of the error `value`, which V8 makes an accessor of its
/// own until a descriptor defines another.
#[allow(dead_code)]
fn smelt_has_stack_accessor(value: &SmeltUnknown, key: JsStr<'_>) -> bool {
    let SmeltUnknown::Object(error) = value else { return false };
    key == "stack" && error.contains_key("__smelt_error")/*@if define_properties*/ && smelt_property_attributes(error.id, key) == SMELT_OPEN_PROPERTY/*@end*/
}
/// The `stack` of an error that nobody has read, which it keeps from now on.
fn smelt_first_stack(error: &SmeltObject) -> Option<SmeltUnknown> {
    if !error.contains_key("__smelt_error") || !matches!(error.get("stack"), Some(SmeltUnknown::Null)) { return None; }
    let text = |name: &str| smelt_erased_to_js_string(&smelt_get_object_field(error, name));
    let stack = SmeltUnknown::String(smelt_error_stack(&text("name"), &text("message")));
    error.insert("stack".to_owned(), stack.clone());
    Some(stack)
}
// @smelt:item-end

// @smelt:item SmeltError when error
/// A JavaScript error.
#[derive(Clone)]
pub struct SmeltError {
    //~ What the program holds here is an error unless it asserted something else to
    //~ be one (`(thrown as Error).message` of a thrown text), which JavaScript
    //~ hands on unchanged, `null` too: reading a property of it throws there.
    value: SmeltUnknown,
}

#[allow(dead_code)]
impl SmeltError {
    /// `new TypeError(message)`.
    pub fn new(class: &str, message: JsString) -> Self {
        Self { value: smelt_error_object(class, message) }
    }
    /// The same error with a further property of its own.
    #[must_use]
    pub fn with(self, name: &str, value: SmeltUnknown) -> Self { self.set_property(name, value); self }
    //~ A `cause` the options lack is no property of the error.
    /// The same error with the `cause` of `options`.
    #[must_use]
    pub fn with_options(self, options: SmeltUnknown) -> Self { if matches!(options, SmeltUnknown::Object(_)) && smelt_has_property(&options, "cause") { self.set_property("cause", smelt_get_unknown_field(&options, "cause")); } self }
    /// `error.name`.
    pub fn name(&self) -> JsString { self.text("name") }
    /// `error.message`.
    pub fn message(&self) -> JsString { self.text("message") }
    /// `error.stack`.
    pub fn stack(&self) -> Option<JsString> { match self.property("stack") { SmeltUnknown::Undefined => None, held => Some(Self::as_text("stack", held)) } }
    fn text(&self, name: &str) -> JsString { Self::as_text(name, self.property(name)) }
    //~ Untyped code can write anything into a property. The use that needs a text
    //~ throws; one that takes any value asks `property`.
    fn as_text(name: &str, held: SmeltUnknown) -> JsString {
        match held {
            SmeltUnknown::String(text) => text,
            other => smelt_throw_builtin_error("TypeError", format!("expected string, got {} at .{name}", smelt_typeof(&other))),
        }
    }
}

smelt_object_handle!(SmeltError);
// @smelt:item-end

// @smelt:item impl_SmeltInspect_for_SmeltError when error
/// An error prints as the object it is.
impl SmeltInspect for SmeltError { fn smelt_inspect(&self, ctx: &mut SmeltInspectContext, depth: usize) -> String { self.value.smelt_inspect(ctx, depth) } }
// @smelt:item-end
