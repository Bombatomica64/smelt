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
    /// `new TypeError(message)`: what an error owns when it is given nothing more. The `stack` is not known.
    pub fn new(class: &str, message: JsString) -> Self {
        Self { value: SmeltUnknown::Object(SmeltObject::new(Vec::from([("__smelt_error".to_owned(), SmeltUnknown::String(class.into())), ("message".to_owned(), SmeltUnknown::String(message)), ("stack".to_owned(), SmeltUnknown::Undefined)]))) }
    }
    /// The same error with a further property of its own.
    #[must_use]
    pub fn with(self, name: &str, value: SmeltUnknown) -> Self { self.set_property(name, value); self }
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
