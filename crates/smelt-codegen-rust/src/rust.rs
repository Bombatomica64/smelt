//! Small Rust source-building primitives for the Rust code generator.
//!
//! This module is intentionally conservative: it does not try to model the full
//! Rust grammar. Instead, it gives codegen a few typed wrappers for the fragments
//! that are easiest to misuse when emitted as raw strings. Future refactors can
//! migrate expression, statement, and item emission here incrementally without
//! changing the MIR-facing codegen API all at once.

/// Where a rendered Rust expression sits on the emitter's precedence ladder,
/// tightest first.
///
/// The producer of an expression states this, so a consumer asks the value
/// whether it needs wrapping instead of reading its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Precedence {
    /// An identifier or dotted field path: `a`, `self.items`.
    Path,
    /// A primary followed only by field, method and index postfixes, with no
    /// path separator in the spine: `a.b()`, `xs[0].y`, `"k".to_owned()`.
    Chain,
    /// Binds as tightly as a postfix expression but does not start a plain
    /// chain: a path call, a turbofish, a parenthesized group, a block, a
    /// `match`, a macro. Generated code spells `(Foo::new()).clone()` for these.
    Atom,
    /// An `as` cast. A further cast needs no parentheses; a postfix does.
    Cast,
    /// A loose top-level operator: a binary or unary operator, a closure, an
    /// `if`, a range.
    Loose,
    /// The producer did not say. Treated as [`Self::Loose`], which can only
    /// cost a pair of parentheses.
    Unstated,
}

impl Precedence {
    /// Whether this expression can take a postfix without changing how the
    /// generated source spells it.
    #[must_use]
    pub fn is_chain(self) -> bool {
        matches!(self, Self::Path | Self::Chain)
    }

    /// Whether a postfix, a cast or a unary operator can be applied to this
    /// expression without parentheses.
    #[must_use]
    pub fn binds_tightly(self) -> bool {
        self <= Self::Atom
    }
}

/// What a value knows about its own form; bare text knows nothing.
pub trait Formed {
    /// How tightly this expression binds.
    fn precedence(&self) -> Precedence;
}

impl Formed for str {
    fn precedence(&self) -> Precedence {
        Precedence::Unstated
    }
}

impl Formed for String {
    fn precedence(&self) -> Precedence {
        Precedence::Unstated
    }
}

impl<T: Formed + ?Sized> Formed for &T {
    fn precedence(&self) -> Precedence {
        (**self).precedence()
    }
}

/// A fact a producer states about an expression, beyond how it binds.
///
/// A fact that describes part of the text carries that part itself (the
/// literal token a string constant wraps), so reading it never slices the
/// rendered text and cannot disagree with it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ExprFact {
    /// Nothing more than its precedence.
    Plain,
    /// `"literal".to_owned()`, the emitter's own spelling of a string
    /// constant. Holds the quoted Rust literal token.
    OwnedLiteral(Box<str>),
    /// `JsString::from("literal")`, the emitter's spelling of a JavaScript
    /// string constant. Holds the quoted Rust literal token (`""` for the
    /// empty string, which is spelled `JsString::new()`).
    JsLiteral(Box<str>),
    /// A bare absent value: `()` (`undefined`) or `JsNull` (`null`), unit
    /// values with no data and no side effects.
    Unit,
    /// The `self` of a method, which refers to the instance.
    Receiver(Lending),
    /// The erased `undefined` constant.
    Undefined,
    /// A tuple-indexed place, see [`RustExpr::indexed_place`].
    IndexedPlace,
    /// A binding that holds a borrowed callback (`&dyn Fn(..)` or `&F`), see
    /// [`RustExpr::borrowed_callback`].
    BorrowedCallback,
    /// A binding that holds a `&T` where MIR types it `T`, see
    /// [`RustExpr::reference`].
    Reference,
    /// A binding that holds a `&mut T` where MIR types it `T`, see
    /// [`RustExpr::unique_reference`].
    UniqueReference,
    /// What a binding that holds a guard refers to, see [`RustExpr::viewed`].
    Viewed,
    /// A binding that holds an element of a list stored as columns, see
    /// [`RustExpr::row`].
    Row,
    /// A binding that holds a frame-owned list as a plain `Vec<T>`, see
    /// [`RustExpr::plain_vec`].
    PlainVec,
    /// A value whose Rust type is `SmeltList<_>`, see
    /// [`RustExpr::smelt_list`].
    SmeltList,
}

/// Who holds the value an expression evaluates to. The producer of the text
/// states it, and [`RustExpr::cloned_value`] and [`RustExpr::borrowed_value`]
/// read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ownership {
    /// A place that keeps the value, or a value nothing is stated of.
    Held,
    /// A copy that [`RustExpr::cloned_value`] took.
    Copied {
        /// The text before this offset is the place it copies.
        base: usize,
        /// What that place is.
        of: Copied,
    },
    /// The answer of a call or a block: nothing else holds it. See
    /// [`RustExpr::owned`].
    Answered,
    /// A binding read for the last time, see [`RustExpr::given_up`].
    GivenUp,
}

/// How a method takes its `self`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lending {
    /// `&self`.
    Shared,
    /// `&mut self`.
    Unique,
}

/// What a copy was taken of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Copied {
    /// A binding, or a field path of one: nothing else writes it.
    Binding,
    /// What a [`RustExpr::reference`] binding refers to.
    Referent,
    /// What a [`RustExpr::unique_reference`] binding refers to.
    UniqueReferent,
    /// What a [`RustExpr::viewed`] binding refers to.
    Viewed,
    /// The `self` of a method, which is a reference already.
    Receiver(Lending),
    /// What a call or a `RefCell` borrow gives.
    Other,
}

/// The spelling of a method-call clone, as [`RustExpr::cloned_value`] appends it.
const CLONE_SUFFIX: &str = ".clone()";

/// A Rust expression fragment that has been rendered as source text, with the
/// facts its producer knows about that text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustExpr {
    /// The rendered source.
    text: String,
    /// How tightly the rendered text binds.
    precedence: Precedence,
    /// Who holds the value.
    ownership: Ownership,
    /// What the producer knows this expression to be, beyond how it binds.
    fact: ExprFact,
    /// Whether this default value resolves through a type's `Default` impl, at
    /// any depth, so a generated impl must bound that type.
    delegates_default: bool,
}

impl RustExpr {
    /// `text`, at `precedence`.
    fn with_precedence(text: impl Into<String>, precedence: Precedence) -> Self {
        Self {
            text: text.into(),
            precedence,
            ownership: Ownership::Held,
            fact: ExprFact::Plain,
            delegates_default: false,
        }
    }

    /// An identifier or field path.
    #[must_use]
    pub fn path(text: impl Into<String>) -> Self {
        Self::with_precedence(text, Precedence::Path)
    }

    /// A postfix chain; see [`Precedence::Chain`].
    #[must_use]
    pub fn chain(text: impl Into<String>) -> Self {
        Self::with_precedence(text, Precedence::Chain)
    }

    /// A tightly binding non-chain; see [`Precedence::Atom`].
    #[must_use]
    pub fn atom(text: impl Into<String>) -> Self {
        Self::with_precedence(text, Precedence::Atom)
    }

    /// An `as` cast.
    #[must_use]
    pub fn cast(text: impl Into<String>) -> Self {
        Self::with_precedence(text, Precedence::Cast)
    }

    /// An expression with a loose top-level operator.
    #[must_use]
    pub fn loose(text: impl Into<String>) -> Self {
        Self::with_precedence(text, Precedence::Loose)
    }

    /// This expression, recorded as evaluating to a value nothing else holds: a
    /// call of a function that answers an owned value, or a block that ends in
    /// one. [`Self::cloned_value`] does not copy it. A postfix builds a new
    /// expression without the record, since a field of it is a place again. A
    /// copy, or a binding given up, says so already.
    #[must_use]
    pub fn owned(mut self) -> Self {
        if self.ownership == Ownership::Held {
            self.ownership = Ownership::Answered;
        }
        self
    }

    /// What a conversion made of this value: the value itself, held as before, or
    /// one that the conversion built.
    #[must_use]
    pub fn converted_to(&self, converted: Self) -> Self {
        if converted == *self {
            converted
        } else {
            converted.owned()
        }
    }

    /// The name a template binds an owned value to (`|smelt_value| ..` over
    /// `into_iter()`, `Some(smelt_value) => ..` of an owned value) and reads in
    /// one place, which takes the value.
    #[must_use]
    pub fn bound(name: impl Into<String>) -> Self {
        Self::path(name).given_up()
    }

    /// A binding that holds a `&T` where the program has a `T`: a parameter spelled
    /// `name: &T`, or an element an iteration lends. [`Self::looked_at`] and
    /// [`Self::lent`] answer the reference itself.
    #[must_use]
    pub fn reference(name: impl Into<String>) -> Self {
        Self {
            fact: ExprFact::Reference,
            ..Self::path(name)
        }
    }

    /// The `T` behind a binding that holds a guard (`Ref<'_, T>`): `(*name)`.
    /// Nothing writes it while the guard is held, so a use that only looks at
    /// it reads it where it is, as it does a binding of its own.
    #[must_use]
    pub fn viewed(name: impl AsRef<str>) -> Self {
        Self::viewed_place(format!("(*{})", name.as_ref()))
    }

    /// An element of a list stored as one array per field: a value of references, one
    /// to each field. Only a field of it is ever read ([`Self::part`]), which is the
    /// place its reference leads to.
    #[must_use]
    pub fn row(name: impl Into<String>) -> Self {
        Self {
            fact: ExprFact::Row,
            ..Self::path(name)
        }
    }

    /// [`Self::viewed`] from the text of the place.
    fn viewed_place(text: String) -> Self {
        Self {
            fact: ExprFact::Viewed,
            ..Self::chain(text)
        }
    }

    /// A binding that holds a `&mut T` where the program has a `T`: a parameter
    /// the function writes into. [`Self::looked_at`] borrows what it refers to.
    #[must_use]
    pub fn unique_reference(name: impl Into<String>) -> Self {
        Self {
            fact: ExprFact::UniqueReference,
            ..Self::path(name)
        }
    }

    /// An expression whose producer does not state its form.
    #[must_use]
    pub fn opaque(text: impl AsRef<str>) -> Self {
        Self::with_precedence(text.as_ref(), Precedence::Unstated)
    }

    /// `text`, a postfix applied to `receiver`: it binds as `receiver` does.
    #[must_use]
    pub fn postfix_on(receiver: &(impl Formed + ?Sized), text: impl Into<String>) -> Self {
        let precedence = if receiver.precedence() == Precedence::Path {
            Precedence::Chain
        } else {
            receiver.precedence()
        };
        Self::with_precedence(text, precedence)
    }

    /// `self` followed by the postfix `suffix` (`.field`, `.method(..)`, `[i]`,
    /// `?`, `(args)`): `self` is parenthesized when it cannot take a postfix,
    /// so the suffix always applies to the whole expression.
    ///
    /// This is the precedence-aware way to splice a receiver; a template that
    /// writes `{receiver}.method()` itself has to state the same decision with
    /// [`Self::parenthesized_if_needed`].
    #[must_use]
    pub fn postfix(&self, suffix: impl AsRef<str>) -> Self {
        let tail = suffix.as_ref();
        if self.precedence.binds_tightly() {
            Self::postfix_on(self, format!("{}{tail}", self.text))
        } else {
            Self::atom(format!("({}){tail}", self.text))
        }
    }

    /// `text`, a field of `base`: a path stays a path, so `self.items` is
    /// spelled without the parentheses a method chain may need.
    #[must_use]
    pub fn field_on(base: &(impl Formed + ?Sized), text: impl Into<String>) -> Self {
        Self::with_precedence(text, base.precedence())
    }

    /// The field `name` of this value, whose type has no `Drop`. A value that
    /// nothing else holds is taken apart, so the field is given up with it. A
    /// field of a place is a place: a read that only looks at it takes no copy.
    #[must_use]
    pub fn part(&self, name: impl std::fmt::Display) -> Self {
        if self.fact == ExprFact::Row {
            return Self::viewed_place(format!("(*{}.{name})", self.text));
        }
        let mut part = if self.precedence == Precedence::Path {
            Self::field_on(self, format!("{}.{name}", self.text))
        } else {
            self.postfix(format!(".{name}"))
        };
        part.ownership = match self.ownership {
            Ownership::Held => Ownership::Held,
            Ownership::GivenUp => Ownership::GivenUp,
            Ownership::Copied { .. } | Ownership::Answered => Ownership::Answered,
        };
        part
    }

    /// Element `index` of the tuple `base`, as a [part](Self::part) of it. It
    /// re-reads a place only when `base` is one.
    #[must_use]
    pub fn tuple_field(base: &Self, index: usize) -> Self {
        let element = base.part(index);
        if base.is_trivial_place() {
            element.indexed_place()
        } else {
            element
        }
    }

    /// `text`, a postfix on `receiver` whose spine holds a path separator or a
    /// turbofish: an [`Precedence::Atom`] at best.
    #[must_use]
    pub fn atom_on(receiver: &(impl Formed + ?Sized), text: impl Into<String>) -> Self {
        Self::with_precedence(text, receiver.precedence().max(Precedence::Atom))
    }

    /// Creates an owned Rust `String` expression from arbitrary string data.
    ///
    /// The literal body is escaped with Rust's debug string formatter, then
    /// `.to_owned()` is appended to match Smelt's generated `String` convention.
    #[must_use]
    pub fn string_literal(value: &str) -> Self {
        let literal = format!("{value:?}");
        Self {
            fact: ExprFact::OwnedLiteral(literal.as_str().into()),
            ..Self::chain(format!("{literal}{TO_OWNED_SUFFIX}"))
        }
    }

    /// A JavaScript string constant: `smelt_text!("x").clone()`, a copy of the
    /// text the runtime builds at the first evaluation and holds from then on. A
    /// use that only looks at it reads that text, without the copy.
    ///
    /// The literal body is escaped with Rust's debug string formatter. A
    /// Python `str` or a host string (a URL, a header name) is a Rust `String`
    /// and uses [`Self::string_literal`] instead.
    #[must_use]
    pub fn js_string_literal(value: &str) -> Self {
        let literal = format!("{value:?}");
        Self {
            fact: ExprFact::JsLiteral(literal.as_str().into()),
            ..js_text(&literal)
        }
    }

    /// A JavaScript string held as UTF-16 code units (one with a lone
    /// surrogate, which Rust text cannot spell): `smelt_text!([0xD83D]).clone()`.
    #[must_use]
    pub fn js_string_units_literal(units: &[u16]) -> Self {
        let listed = units
            .iter()
            .map(|unit| format!("0x{unit:04X}"))
            .collect::<Vec<_>>()
            .join(", ");
        js_text(&format!("[{listed}]"))
    }

    /// The unit value, which is also how an absent constant renders.
    #[must_use]
    pub fn unit() -> Self {
        Self {
            fact: ExprFact::Unit,
            ..Self::atom("()")
        }
    }

    /// The bare `null` value, the runtime's `JsNull` unit struct.
    #[must_use]
    pub fn js_null() -> Self {
        Self {
            fact: ExprFact::Unit,
            ..Self::path("JsNull")
        }
    }

    /// The `self` of a method that takes it as `lent`: a reference already.
    #[must_use]
    pub(crate) fn receiver(lent: Lending) -> Self {
        Self {
            fact: ExprFact::Receiver(lent),
            ..Self::path("self")
        }
    }

    /// The erased `undefined` constant.
    #[must_use]
    pub fn undefined() -> Self {
        Self {
            fact: ExprFact::Undefined,
            ..Self::atom("SmeltUnknown::Undefined")
        }
    }

    /// This expression, recorded as a tuple-indexed place such as `a.0`: it binds
    /// as a chain but re-reads a binding with no evaluation, as a path does.
    #[must_use]
    pub fn indexed_place(mut self) -> Self {
        self.fact = ExprFact::IndexedPlace;
        self
    }

    /// This binding, recorded as holding a borrowed callback: a function
    /// parameter or a capture of one that the emitted Rust spells `&dyn Fn(..)`
    /// (or `&F`) rather than an owned handle. The emitter calls it directly and
    /// wraps it before storing it. Only a bare binding carries the fact; any
    /// postfix builds a new expression without it.
    #[must_use]
    pub fn borrowed_callback(mut self) -> Self {
        self.fact = ExprFact::BorrowedCallback;
        self
    }

    /// Whether this expression is a binding holding a borrowed callback.
    #[must_use]
    pub fn is_borrowed_callback(&self) -> bool {
        self.fact == ExprFact::BorrowedCallback
    }

    /// This binding, recorded as holding a list in a plain `Vec<T>` rather
    /// than a shared `SmeltList<T>`: a list receiver reads and writes it in
    /// place instead of through the shared cell's `borrow()`/`borrow_mut()`.
    /// Like every fact, a postfix builds a new expression without it.
    #[must_use]
    pub fn plain_vec(mut self) -> Self {
        self.fact = ExprFact::PlainVec;
        self
    }

    /// The shared `SmeltList<T>` built from this plain `Vec<T>` list binding,
    /// which it consumes.
    #[must_use]
    pub fn vec_into_smelt_list(&self) -> Self {
        Self::atom(format!("SmeltList::from({})", self.text)).smelt_list()
    }

    /// This expression, recorded as having the Rust type `SmeltList<_>`. A
    /// list operation may also build a bare `Vec<_>`, which a list-typed slot
    /// has to wrap; an expression with this fact goes in as it is. Like every
    /// fact, a postfix builds a new expression without it.
    #[must_use]
    pub fn smelt_list(mut self) -> Self {
        self.fact = ExprFact::SmeltList;
        self
    }

    /// This binding, recorded as read for the last time: MIR moves its value
    /// here, so [`Self::cloned_value`] answers the binding itself. A template
    /// may still borrow it before it takes it; one that takes it twice binds it
    /// first, or the generated program does not compile. Only a bare binding
    /// that owns its value carries the fact, and a binding with another fact
    /// keeps that one.
    #[must_use]
    pub fn given_up(mut self) -> Self {
        if self.fact == ExprFact::Plain && self.precedence == Precedence::Path {
            self.ownership = Ownership::GivenUp;
        }
        self
    }

    /// Whether this expression is known to have the type `SmeltList<_>`.
    #[must_use]
    pub fn is_smelt_list(&self) -> bool {
        self.fact == ExprFact::SmeltList
    }

    /// The elements of this freshly built list (a `Vec<T>` or a uniquely held
    /// `SmeltList<T>`) as a plain `Vec<T>`.
    #[must_use]
    pub fn into_vec_elements(&self) -> Self {
        Self::atom(format!("Into::<Vec<_>>::into({})", self.text))
    }

    /// Whether this expression is a binding holding a plain `Vec<T>` list.
    #[must_use]
    pub fn is_plain_vec(&self) -> bool {
        self.fact == ExprFact::PlainVec
    }

    /// This default value, recorded as resolving through `Default`.
    #[must_use]
    pub fn delegating_default(mut self) -> Self {
        self.delegates_default = true;
        self
    }

    /// This default value, delegating exactly when one of `parts` does.
    #[must_use]
    pub fn delegating_with<'a>(mut self, parts: impl IntoIterator<Item = &'a Self>) -> Self {
        self.delegates_default |= parts.into_iter().any(Self::delegates_default);
        self
    }

    /// Whether this default value resolves through a type's `Default` impl.
    #[must_use]
    pub fn delegates_default(&self) -> bool {
        self.delegates_default
    }

    /// Whether this expression is a bare absent value, `()` or `JsNull`.
    #[must_use]
    pub fn is_unit(&self) -> bool {
        self.fact == ExprFact::Unit
    }

    /// Whether this expression is the `self` receiver.
    #[must_use]
    pub fn is_receiver(&self) -> bool {
        matches!(self.fact, ExprFact::Receiver(_))
    }

    /// Whether this expression is the erased `undefined` constant.
    #[must_use]
    pub fn is_undefined(&self) -> bool {
        self.fact == ExprFact::Undefined
    }

    /// The quoted Rust literal token this expression builds a string from,
    /// when it is the emitter's own spelling of a string constant
    /// (`"x".to_owned()` or `smelt_text!("x").clone()`).
    #[must_use]
    pub fn string_literal_token(&self) -> Option<&str> {
        match &self.fact {
            ExprFact::OwnedLiteral(literal) | ExprFact::JsLiteral(literal) => Some(literal),
            ExprFact::Plain
            | ExprFact::Unit
            | ExprFact::Receiver(_)
            | ExprFact::Undefined
            | ExprFact::IndexedPlace
            | ExprFact::Viewed
            | ExprFact::Row
            | ExprFact::BorrowedCallback
            | ExprFact::Reference
            | ExprFact::UniqueReference
            | ExprFact::PlainVec
            | ExprFact::SmeltList => None,
        }
    }

    /// Whether this expression already ends in a `.clone()` call.
    #[must_use]
    pub fn has_clone_tail(&self) -> bool {
        matches!(self.ownership, Ownership::Copied { .. })
    }

    /// Whether duplicating this expression re-reads a binding without
    /// re-evaluating anything or moving it twice.
    #[must_use]
    pub fn is_trivial_place(&self) -> bool {
        self.precedence == Precedence::Path
            || matches!(self.fact, ExprFact::IndexedPlace | ExprFact::Viewed)
    }

    /// How tightly this expression binds.
    #[must_use]
    pub fn binding(&self) -> Precedence {
        self.precedence
    }

    /// The owned text of this value: a copy, unless it is owned already or
    /// [given up](Self::given_up) here. Every template that needs an owned
    /// operand splices this, never the operand's text and `.clone()`: only this
    /// function knows when the copy is not needed.
    ///
    /// `X.clone().clone()` computes exactly `X.clone()`: `Clone::clone` takes
    /// `&self` and returns an owned value, so a second call re-copies a temporary
    /// nothing else observes. A chain keeps the plain `value.clone()` spelling; any
    /// other form is parenthesised so the result splices into a larger expression.
    #[must_use]
    pub fn cloned_value(&self) -> Self {
        if self.ownership != Ownership::Held {
            return self.clone();
        }
        if self.precedence.is_chain() {
            Self::chain(self.text.clone()).with_clone_suffix(self.copied())
        } else {
            Self::atom(format!("({})", self.text)).with_clone_suffix(Copied::Other)
        }
    }

    /// What a copy of this chain is taken of.
    fn copied(&self) -> Copied {
        if self.fact == ExprFact::Reference {
            Copied::Referent
        } else if self.fact == ExprFact::UniqueReference {
            Copied::UniqueReferent
        } else if self.fact == ExprFact::Viewed {
            Copied::Viewed
        } else if let ExprFact::Receiver(lent) = self.fact {
            Copied::Receiver(lent)
        } else if self.precedence == Precedence::Path {
            Copied::Binding
        } else {
            Copied::Other
        }
    }

    /// This expression followed by `.clone()`, recording where the copied
    /// place ends. The only producer of [`Ownership::Copied`].
    fn with_clone_suffix(mut self, of: Copied) -> Self {
        self.ownership = Ownership::Copied {
            base: self.text.len(),
            of,
        };
        self.text.push_str(CLONE_SUFFIX);
        self
    }

    /// The place this expression copies, for a use that only inspects it.
    ///
    /// `a.clone().is_some()` and `a.is_some()` test equal values; when the
    /// trailing `.clone()` is one [`Self::cloned_value`] added, the inspection
    /// reads the place itself. Anything else is returned unchanged.
    #[must_use]
    pub fn inspected(&self) -> Self {
        match self.ownership {
            Ownership::Copied { base, .. } if self.precedence.is_chain() => {
                Self::chain(self.text[..base].to_owned())
            }
            Ownership::Held
            | Ownership::Copied { .. }
            | Ownership::Answered
            | Ownership::GivenUp => self.clone(),
        }
    }

    /// This value for a use that looks at it and may run code of the program
    /// while it looks: a getter, a proxy's trap, a `toString`.
    ///
    /// A copied binding is read where it is, since nothing else can write it: a
    /// binding that other code writes lives in a cell. Any other copy stays. It
    /// may be what ends the borrow of a cell before that code writes the cell.
    /// A use that runs no such code reads [`Self::inspected`].
    #[must_use]
    pub fn read_in_place(&self) -> Self {
        match self.ownership {
            Ownership::Copied {
                base,
                of: Copied::Binding,
            } => Self::path(self.text[..base].to_owned()),
            Ownership::Copied {
                base,
                of: Copied::Referent,
            } => Self::reference(self.text[..base].to_owned()),
            Ownership::Copied {
                base,
                of: Copied::UniqueReferent,
            } => Self::unique_reference(self.text[..base].to_owned()),
            Ownership::Copied {
                base,
                of: Copied::Viewed,
            } => Self::viewed_place(self.text[..base].to_owned()),
            Ownership::Copied {
                of: Copied::Receiver(lent),
                ..
            } => Self::receiver(lent),
            Ownership::Held
            | Ownership::Copied { .. }
            | Ownership::Answered
            | Ownership::GivenUp => self.clone(),
        }
    }

    /// The value itself, as a place: what a binding that holds a reference
    /// refers to, any other expression as it is.
    #[must_use]
    pub fn referent(&self) -> Self {
        match self.fact {
            ExprFact::Reference | ExprFact::UniqueReference | ExprFact::Receiver(_) => {
                Self::atom(format!("(*{})", self.tight()))
            }
            ExprFact::Plain
            | ExprFact::OwnedLiteral(_)
            | ExprFact::JsLiteral(_)
            | ExprFact::Unit
            | ExprFact::Undefined
            | ExprFact::IndexedPlace
            | ExprFact::Viewed
            | ExprFact::Row
            | ExprFact::BorrowedCallback
            | ExprFact::PlainVec
            | ExprFact::SmeltList => self.clone(),
        }
    }

    /// A shared borrow of [`Self::read_in_place`].
    #[must_use]
    pub fn looked_at(&self) -> Self {
        let place = self.read_in_place();
        match place.fact {
            ExprFact::Reference | ExprFact::Receiver(Lending::Shared) => place,
            ExprFact::UniqueReference | ExprFact::Receiver(Lending::Unique) => {
                Self::loose(format!("&*{}", place.text))
            }
            ExprFact::Plain
            | ExprFact::OwnedLiteral(_)
            | ExprFact::JsLiteral(_)
            | ExprFact::Unit
            | ExprFact::Undefined
            | ExprFact::IndexedPlace
            | ExprFact::Viewed
            | ExprFact::Row
            | ExprFact::BorrowedCallback
            | ExprFact::PlainVec
            | ExprFact::SmeltList => Self::loose(format!("&{}", place.tight())),
        }
    }

    /// This value as the argument for a `&T` parameter of a function of the
    /// program: [`Self::looked_at`], where a value that no binding holds is a
    /// temporary that lives to the end of the call's statement.
    #[must_use]
    pub fn lent(&self) -> Self {
        if self.read_in_place().is_trivial_place() {
            self.looked_at()
        } else {
            Self::loose(format!("&{}", self.tight()))
        }
    }

    /// What `let name = ..` binds for uses that only look at the value: a borrow
    /// of the binding that holds it, or the value where no binding does.
    #[must_use]
    pub fn named_for_a_look(&self) -> Self {
        if self.read_in_place().is_trivial_place() {
            self.looked_at()
        } else {
            self.clone()
        }
    }

    /// A shared borrow of the value this expression evaluates to.
    ///
    /// A chain keeps the plain `&value` spelling and loses a trailing `.clone()`:
    /// `a.clone()` and `a` borrow equal values, so the copy is dead weight behind
    /// a `&`. Any looser expression is parenthesised so the `&` cannot bind more
    /// tightly than the caller meant.
    #[must_use]
    pub fn borrowed_value(&self) -> Self {
        if !self.precedence.is_chain() {
            return Self::loose(format!("&({})", self.text));
        }
        if self.read_in_place().is_receiver() {
            return self.looked_at();
        }
        let place = match self.ownership {
            // The binding is the borrow.
            Ownership::Copied {
                of: Copied::Referent,
                ..
            } => return self.read_in_place(),
            Ownership::Copied { base, .. } => &self.text[..base],
            Ownership::Held | Ownership::Answered | Ownership::GivenUp => self.text.as_str(),
        };
        Self::loose(format!("&{place}"))
    }

    /// The text, spliced where the surrounding template delimits it: a call or
    /// macro argument, a `let` initializer, a block's tail, a list or tuple
    /// element, a match arm. Any expression stands there unchanged.
    ///
    /// `RustExpr` deliberately has no `Display`: every splice into a template
    /// states its position through this or one of [`Self::tight`],
    /// [`Self::as_binary_operand`] and [`Self::as_cast_operand`], so a splice
    /// without a precedence decision does not compile.
    #[must_use]
    pub fn delimited(&self) -> &str {
        &self.text
    }

    /// The text where it must bind as tightly as a postfix or unary operand
    /// needs: the receiver of `.method()`, `[i]` or `?`, a callee, or the
    /// operand of `&`, `*`, `!` or unary `-`. Parenthesized only when it does
    /// not already bind that tightly.
    #[must_use]
    pub fn tight(&self) -> std::borrow::Cow<'_, str> {
        if self.precedence.binds_tightly() {
            std::borrow::Cow::Borrowed(&self.text)
        } else {
            std::borrow::Cow::Owned(format!("({})", self.text))
        }
    }

    /// The text, parenthesized only when it cannot take a postfix.
    #[must_use]
    pub fn parenthesized_if_needed(&self) -> String {
        if self.precedence.binds_tightly() {
            self.text.clone()
        } else {
            format!("({})", self.text)
        }
    }

    /// The text as an operand of a binary operator (`==`, `&&`, `+`, ...):
    /// anything that binds at least as tightly as a cast stays bare, anything
    /// looser is parenthesized, so the operator can never re-associate a part of
    /// this expression with its neighbour.
    #[must_use]
    pub fn as_binary_operand(&self) -> String {
        self.as_cast_operand()
    }

    /// The text as the operand of an `as` cast: a cast or a unary operator binds
    /// at least as tightly, anything looser is parenthesized.
    #[must_use]
    pub fn as_cast_operand(&self) -> String {
        if self.precedence <= Precedence::Cast {
            self.text.clone()
        } else {
            format!("({})", self.text)
        }
    }

    /// The text as the value a block ends with (`{ value }`).
    ///
    /// Rust reads a block-like expression at the start of a statement as the
    /// whole statement, so `{ match x { .. } + y }` does not parse. An operator
    /// or a cast that begins with one is parenthesized.
    #[must_use]
    pub fn as_block_value(&self) -> std::borrow::Cow<'_, str> {
        let operates = matches!(self.precedence, Precedence::Cast | Precedence::Loose);
        let begins_with_block = ["match ", "{", "unsafe {"]
            .iter()
            .any(|opening| self.text.starts_with(opening));
        if operates && begins_with_block {
            std::borrow::Cow::Owned(format!("({})", self.text))
        } else {
            std::borrow::Cow::Borrowed(&self.text)
        }
    }

    /// Returns the rendered source text for this expression.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Consumes the expression and returns its rendered source text.
    #[must_use]
    pub fn into_string(self) -> String {
        self.text
    }
}

impl Formed for RustExpr {
    fn precedence(&self) -> Precedence {
        self.precedence
    }
}

impl From<String> for RustExpr {
    /// Text whose producer states nothing about it.
    fn from(text: String) -> Self {
        Self::opaque(text)
    }
}

impl From<&str> for RustExpr {
    /// Text whose producer states nothing about it.
    fn from(text: &str) -> Self {
        Self::opaque(text)
    }
}

impl From<RustExpr> for String {
    fn from(expr: RustExpr) -> Self {
        expr.text
    }
}

impl std::borrow::Borrow<str> for RustExpr {
    /// Lets a slice of expressions `join` into a comma-separated list.
    fn borrow(&self) -> &str {
        &self.text
    }
}

impl AsRef<str> for RustExpr {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

/// The `.to_owned()` that follows the emitter's own spelling of a string constant.
const TO_OWNED_SUFFIX: &str = ".to_owned()";

/// A copy of the runtime's shared text of `literal`, a quoted Rust string or a
/// list of code units. `smelt_text!` answers a reference to that text.
fn js_text(literal: &str) -> RustExpr {
    RustExpr::reference(format!("smelt_text!({literal})")).cloned_value()
}

/// Renders the erased-string construction for a rendered `String`-typed expression.
///
/// `SmeltUnknown::String` holds a `JsString`, so an owned `String` is converted
/// at this seam. When the expression is the emitter's own spelling of a string
/// constant, in either language, the erased value shares the constant's text
/// (`smelt_text!`). Every other expression is converted with `.into()`, which is
/// a no-op for a `JsString` and a copy into code units for a `String`.
#[must_use]
pub fn erased_string(value: &RustExpr) -> RustExpr {
    if let Some(literal) = value.string_literal_token() {
        return RustExpr::atom(format!(
            "SmeltUnknown::String({})",
            js_text(literal).delimited()
        ));
    }
    if value.precedence == Precedence::Path {
        return RustExpr::atom(format!(
            "SmeltUnknown::String({value}.into())",
            value = value.tight()
        ));
    }
    RustExpr::atom(format!(
        "SmeltUnknown::String(({value}).into())",
        value = value.delimited()
    ))
}

/// One `name: value` of a struct literal.
#[derive(Clone, Debug)]
pub(crate) struct FieldInit {
    /// The Rust name of the field.
    pub(crate) name: String,
    /// The Rust text of its value.
    pub(crate) value: String,
}

impl FieldInit {
    /// The initializer that gives the field `name` the `value`.
    pub(crate) fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }

    /// The `fields` as a struct literal lists them.
    pub(crate) fn list(fields: &[Self]) -> String {
        let texts: Vec<String> = fields.iter().map(ToString::to_string).collect();
        texts.join(", ")
    }

    /// [`may_act`] of the value.
    pub(crate) fn acts(&self) -> bool {
        may_act(&self.value)
    }

    /// Whether the value depends on when it is evaluated: it [acts](Self::acts), or it
    /// reads an object or a shared variable that another initializer may change.
    pub(crate) fn has_a_turn(&self) -> bool {
        self.acts()
            || [".borrow()", ".get()"]
                .iter()
                .any(|read| self.value.contains(read))
    }
}

/// Whether evaluating the expression `text` may run code of the program or throw.
///
/// A read of an untyped value does both; a name, a constant, a copy and a new closure do
/// neither. It answers `true` where the text does not tell.
pub(crate) fn may_act(text: &str) -> bool {
    const QUIET: [&str; 10] = [
        "::std::default::Default::default()",
        "JsString::new()",
        "smelt_text!(",
        "Some(",
        ".to_owned()",
        ".or(",
        ".smelt_cells()",
        ".borrow()",
        ".clone()",
        ".get()",
    ];
    let is_closure = text
        .strip_prefix("::std::rc::Rc::new(")
        .is_some_and(|made| made.starts_with('|') || made.starts_with("move |"));
    let rest = QUIET
        .iter()
        .fold(text.to_owned(), |left, quiet| left.replace(quiet, ""));
    !is_closure && rest.contains(['(', '?', '['])
}

impl std::fmt::Display for FieldInit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.name, self.value)
    }
}

/// A line-oriented writer for Rust source with indentation support.
#[derive(Debug, Default, Clone)]
pub struct CodeWriter {
    /// The accumulated source text.
    output: String,
    /// The current indentation depth in four-space units.
    indent: usize,
}

impl CodeWriter {
    /// Creates an empty Rust source writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a complete source line at the current indentation level.
    pub fn line(&mut self, text: impl AsRef<str>) {
        for _ in 0..self.indent {
            self.output.push_str("    ");
        }
        self.output.push_str(text.as_ref());
        self.output.push('\n');
    }

    /// Appends a blank line.
    pub fn blank_line(&mut self) {
        self.output.push('\n');
    }

    /// Appends a braced block and runs the callback at one deeper indentation.
    ///
    /// The `header` must contain the text before the opening brace, for example
    /// `fn main()` or `impl Widget`. The writer emits both braces and newlines.
    pub fn block(&mut self, header: impl AsRef<str>, body: impl FnOnce(&mut Self)) {
        self.line(format!("{} {{", header.as_ref()));
        self.indent = self.indent.saturating_add(1);
        body(self);
        self.indent = self.indent.saturating_sub(1);
        self.line("}");
    }

    /// Consumes the writer and returns the accumulated source text.
    #[must_use]
    pub fn finish(self) -> String {
        self.output
    }
}

#[cfg(test)]
mod tests {
    use super::{CodeWriter, Precedence, RustExpr, erased_string};

    /// The emitter's own literal spelling erases straight from the `&'static str`,
    /// so an erased constant shares one text instead of building a `String` and
    /// copying it into code units.
    #[test]
    fn erases_a_string_literal_without_an_intermediate_string() {
        assert_eq!(
            erased_string(&RustExpr::string_literal("hi")).as_str(),
            r#"SmeltUnknown::String(smelt_text!("hi").clone())"#
        );
    }

    /// A JavaScript string literal is the runtime's shared text, typed and
    /// erased, the empty one included.
    #[test]
    fn spells_and_erases_a_javascript_string_literal() {
        assert_eq!(
            RustExpr::js_string_literal("a\"b").as_str(),
            r#"smelt_text!("a\"b").clone()"#
        );
        assert_eq!(
            RustExpr::js_string_literal("").as_str(),
            r#"smelt_text!("").clone()"#
        );
        assert_eq!(
            RustExpr::js_string_units_literal(&[0xD83D]).as_str(),
            "smelt_text!([0xD83D]).clone()"
        );
        assert_eq!(
            erased_string(&RustExpr::js_string_literal("hi")).as_str(),
            r#"SmeltUnknown::String(smelt_text!("hi").clone())"#
        );
        assert_eq!(
            erased_string(&RustExpr::js_string_literal("")).as_str(),
            r#"SmeltUnknown::String(smelt_text!("").clone())"#
        );
    }

    /// A path needs no parentheses (`.into()` binds tighter than any operator),
    /// but anything that could end in a binary operator does, or the conversion
    /// would attach to that operator's right operand instead of the whole value.
    #[test]
    fn parenthesizes_every_erased_expression_that_is_not_a_path() {
        assert_eq!(
            erased_string(&RustExpr::path("self.message")).as_str(),
            "SmeltUnknown::String(self.message.into())"
        );
        assert_eq!(
            erased_string(&RustExpr::loose("left + right")).as_str(),
            "SmeltUnknown::String((left + right).into())"
        );
        // Two literals concatenated are not one literal: the `.to_owned()` suffix
        // belongs to the second operand, not to the whole expression.
        assert_eq!(
            erased_string(&RustExpr::loose(r#""a".to_owned() + &"b".to_owned()"#)).as_str(),
            r#"SmeltUnknown::String(("a".to_owned() + &"b".to_owned()).into())"#
        );
    }

    /// A binding read for the last time is owned as it is; what is built on it is
    /// an ordinary expression again.
    #[test]
    fn a_binding_given_up_is_never_cloned() {
        let last = RustExpr::path("items").given_up();
        assert_eq!(last.cloned_value().as_str(), "items");
        assert_eq!(last.cloned_value().cloned_value().as_str(), "items");
        assert_eq!(
            last.postfix(".name").cloned_value().as_str(),
            "items.name.clone()"
        );
        assert_eq!(
            RustExpr::chain("a.b").given_up().cloned_value().as_str(),
            "a.b.clone()"
        );
        assert!(
            RustExpr::path("f")
                .borrowed_callback()
                .given_up()
                .is_borrowed_callback()
        );
    }

    /// An owned copy is taken once: a chain that already ends in `.clone()` is not
    /// cloned again, and a form that cannot take a postfix is parenthesised.
    #[test]
    fn an_owned_copy_clones_only_what_is_not_owned() {
        assert_eq!(
            RustExpr::path("items").cloned_value().as_str(),
            "items.clone()"
        );
        let owned = RustExpr::path("items").cloned_value();
        assert!(owned.has_clone_tail());
        assert_eq!(owned.cloned_value().as_str(), "items.clone()");
        assert_eq!(
            RustExpr::atom("Foo::new()").cloned_value().as_str(),
            "(Foo::new()).clone()"
        );
        assert_eq!(
            RustExpr::loose("a + b").cloned_value().as_str(),
            "(a + b).clone()"
        );
        let owned_atom = RustExpr::atom("Foo::new()").cloned_value();
        assert_eq!(owned_atom.cloned_value().as_str(), "(Foo::new()).clone()");
        assert_eq!(RustExpr::opaque("a").cloned_value().as_str(), "(a).clone()");
        // Text that merely ends in `.clone()` states no clone: only the
        // constructor that appends the suffix records it.
        assert!(!RustExpr::chain("items.clone()").has_clone_tail());
    }

    /// A borrow drops a chain's trailing clone, and keeps `&` off a looser operator.
    #[test]
    fn a_borrow_reads_through_a_trailing_clone() {
        assert_eq!(RustExpr::path("items").borrowed_value().as_str(), "&items");
        let owned = RustExpr::path("items").cloned_value();
        assert_eq!(owned.borrowed_value().as_str(), "&items");
        let field = RustExpr::path("self.items")
            .postfix(".first()")
            .cloned_value();
        assert_eq!(field.borrowed_value().as_str(), "&self.items.first()");
        // A postfix applied after the clone ends the clone's reach.
        assert_eq!(
            owned.postfix(".len()").borrowed_value().as_str(),
            "&items.clone().len()"
        );
        assert_eq!(
            RustExpr::loose("a + b").borrowed_value().as_str(),
            "&(a + b)"
        );
    }

    /// A use that may run code of the program reads a copied binding in place, and
    /// keeps the copy of anything that may hold a cell's borrow.
    #[test]
    fn a_look_keeps_the_copy_that_ends_a_borrow() {
        let local = RustExpr::path("items").cloned_value();
        assert_eq!(local.looked_at().as_str(), "&items");
        assert_eq!(
            local.read_in_place().cloned_value().as_str(),
            "items.clone()"
        );
        let cell = RustExpr::path("cell").postfix(".borrow()").cloned_value();
        assert_eq!(cell.looked_at().as_str(), "&cell.borrow().clone()");
        let target = RustExpr::atom("(*cell.borrow())").cloned_value();
        assert_eq!(target.looked_at().as_str(), "&((*cell.borrow())).clone()");
        assert_eq!(
            RustExpr::path("items").given_up().looked_at().as_str(),
            "&items"
        );
        let written = RustExpr::unique_reference("items").cloned_value();
        assert_eq!(written.as_str(), "items.clone()");
        assert_eq!(written.looked_at().as_str(), concat!("&", "*items"));
    }

    /// A lent binding is borrowed, a reference is handed on, and a temporary or
    /// the copy that ends a cell's borrow is borrowed whole.
    #[test]
    fn a_lent_value_is_borrowed_where_it_is_held() {
        let local = RustExpr::path("item").cloned_value();
        assert_eq!(local.lent().as_str(), "&item");
        let reference = RustExpr::reference("item");
        assert_eq!(reference.lent().as_str(), "item");
        assert_eq!(reference.cloned_value().as_str(), "item.clone()");
        assert_eq!(reference.cloned_value().lent().as_str(), "item");
        assert_eq!(reference.postfix(".name").lent().as_str(), "&item.name");
        let cell = RustExpr::path("cell").postfix(".borrow()").cloned_value();
        assert_eq!(cell.lent().as_str(), "&cell.borrow().clone()");
    }

    /// A postfix applies to the whole receiver: a loose or unstated receiver is
    /// parenthesized, a path becomes a chain, a chain stays one.
    #[test]
    fn a_postfix_wraps_a_receiver_that_cannot_take_one() {
        let negated = RustExpr::loose("-1.0");
        assert_eq!(
            negated.postfix(".to_string()").as_str(),
            "(-1.0).to_string()"
        );
        assert_eq!(
            RustExpr::cast("x as f64").postfix(".abs()").as_str(),
            "(x as f64).abs()"
        );
        assert_eq!(RustExpr::opaque("a").postfix("?").as_str(), "(a)?");
        let chained = RustExpr::path("xs").postfix(".len()");
        assert_eq!(chained.as_str(), "xs.len()");
        assert_eq!(chained.binding(), Precedence::Chain);
        assert_eq!(
            RustExpr::atom("Foo::new()").postfix(".x").binding(),
            Precedence::Atom
        );
        // `-x.abs()` would negate the absolute value; the operand is wrapped.
        assert_eq!(negated.as_binary_operand(), "(-1.0)");
    }

    /// A string constant's literal token travels in its fact: the erasure reads
    /// it from there, never by cutting the rendered text.
    #[test]
    fn a_literal_fact_carries_its_token() {
        let owned = RustExpr::string_literal("a\"b");
        assert_eq!(
            erased_string(&owned).as_str(),
            r#"SmeltUnknown::String(smelt_text!("a\"b").clone())"#
        );
        // A postfix on the literal is no longer the literal.
        let longer = owned.postfix(".to_uppercase()");
        assert_eq!(
            erased_string(&longer).as_str(),
            r#"SmeltUnknown::String(("a\"b".to_owned().to_uppercase()).into())"#
        );
    }

    /// A block value that begins with a block is no statement: it is parenthesized.
    #[test]
    fn a_block_value_does_not_begin_with_a_statement() {
        let chosen = "match x { _ => 1.0 }";
        let sum = RustExpr::loose(format!("{chosen} + y"));
        assert_eq!(sum.as_block_value(), format!("({chosen} + y)"));
        assert_eq!(RustExpr::atom(chosen).as_block_value(), chosen);
        assert_eq!(RustExpr::loose("y + x").as_block_value(), "y + x");
    }

    /// Each binding level answers the two inlining questions on its own terms.
    #[test]
    fn precedence_decides_parentheses() {
        assert_eq!(RustExpr::chain("a.b()").parenthesized_if_needed(), "a.b()");
        assert_eq!(
            RustExpr::cast("a as i64").parenthesized_if_needed(),
            "(a as i64)"
        );
        assert_eq!(RustExpr::cast("a as i64").as_cast_operand(), "a as i64");
        assert_eq!(RustExpr::loose("a + b").as_cast_operand(), "(a + b)");
        assert_eq!(RustExpr::opaque("a").parenthesized_if_needed(), "(a)");
    }

    #[test]
    fn renders_owned_string_literals_with_escaping() {
        assert_eq!(
            RustExpr::string_literal("a\n\"b\"").as_str(),
            "\"a\\n\\\"b\\\"\".to_owned()"
        );
    }

    #[test]
    fn writes_indented_blocks() {
        let mut writer = CodeWriter::new();
        writer.block("fn main()", |writer| {
            writer.line("let value = 1;");
        });

        assert_eq!(writer.finish(), "fn main() {\n    let value = 1;\n}\n");
    }
}

/// A Rust type fragment that has already been rendered as source text.
///
/// Deliberately a newtype over `String` rather than a structured type. Every
/// structural rendering decision of the canonical lowering entry point
/// (`FunctionEmitter::rust_type`) — container spellings, the one-tuple `(T,)`
/// form, the `impl Fn` versus `Rc<dyn Fn>` split, inference placeholders — is
/// a place a re-derived `Display` implementation could differ by a character.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about what one rendered type spells"
)]
pub struct RustType {
    /// The rendered Rust text.
    text: String,
    /// What the type is, recorded by the arm that rendered it.
    shape: RustShape,
    /// Whether a typed `dyn Fn` callable appears anywhere inside this type.
    holds_callable: bool,
    /// Whether the erased runtime carrier appears anywhere inside this type.
    holds_carrier: bool,
    /// Whether the rendered type spells an erased value anywhere inside it.
    spells_erased: bool,
    /// Whether the rendered type spells a type parameter anywhere inside it.
    spells_type_param: bool,
    /// Whether an argument anywhere inside it is left to inference (`_`).
    is_inferred: bool,
    /// For a nominal type spelled with type arguments ([`RustShape::GenericClass`]):
    /// its path and its argument list, kept apart so an expression position can
    /// spell the turbofish (`Name::<A, B>`) without re-parsing the text.
    generic_parts: Option<GenericParts>,
}

/// The path and the argument texts of a generic nominal type ([`RustType::generic_class`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct GenericParts {
    /// The type's path, `Name`.
    path: String,
    /// The argument texts, in order.
    args: Vec<String>,
}

/// What a rendered Rust type is, for a decision that depends on the output type
/// rather than the MIR type.
///
/// MIR cannot answer these on its own: whether a `T` erases, or a union stays
/// on the dynamic carrier, depends on the scope the type renders in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustShape {
    /// The runtime carrier `SmeltUnknown`.
    Erased,
    /// The erased callable `SmeltErasedFunction`.
    ErasedFunction,
    /// A typed callable, `Rc<dyn Fn(..)>` or `impl Fn(..)`.
    Callable,
    /// A type parameter spelled as a Rust generic.
    Generic,
    /// A nominal type spelled with type arguments (`Name<..>`).
    GenericClass,
    /// Any other concrete type.
    Concrete,
}

impl RustType {
    /// A concrete type holding no callable, from already-rendered text.
    #[must_use]
    pub fn raw(text: impl Into<String>) -> Self {
        Self::with_shape(text, RustShape::Concrete)
    }

    /// A Python value of no static type. It is its own concrete type to every
    /// representation decision, and an erased value to every measure.
    #[must_use]
    pub fn python_value() -> Self {
        let mut rendered = Self::raw(crate::contract::PYTHON_VALUE_TYPE);
        rendered.spells_erased = true;
        rendered
    }

    /// `text`, of the given shape.
    #[must_use]
    pub fn with_shape(text: impl Into<String>, shape: RustShape) -> Self {
        Self {
            text: text.into(),
            shape,
            holds_callable: shape == RustShape::Callable,
            holds_carrier: shape == RustShape::Erased,
            spells_erased: matches!(shape, RustShape::Erased | RustShape::ErasedFunction),
            spells_type_param: shape == RustShape::Generic,
            is_inferred: false,
            generic_parts: None,
        }
    }

    /// The nominal type `path<args..>`, holding what its arguments hold.
    /// [`Self::expression_path`] spells it in an expression position.
    #[must_use]
    pub fn generic_class<'a>(
        path_text: impl Into<String>,
        arg_types: impl IntoIterator<Item = &'a Self>,
    ) -> Self {
        let path = path_text.into();
        let args = arg_types.into_iter().collect::<Vec<_>>();
        let arg_texts = args
            .iter()
            .map(|arg| arg.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut rendered = Self::with_shape(
            format!("{path}<{}>", arg_texts.join(", ")),
            RustShape::GenericClass,
        )
        .holding(args);
        rendered.generic_parts = Some(GenericParts {
            path,
            args: arg_texts,
        });
        rendered
    }

    /// This type as a path in an expression position: a generic nominal type
    /// spells its arguments as a turbofish (`Name::<A, B>`), so a constructor
    /// call through it never leaves them to inference; any other type is its
    /// text.
    #[must_use]
    pub fn expression_path(&self) -> String {
        match &self.generic_parts {
            Some(parts) => format!("{}::<{}>", parts.path, parts.args.join(", ")),
            None => self.text.clone(),
        }
    }

    /// The type arguments as this type spells them, `<A, B>`; nothing for a type
    /// that has none.
    #[must_use]
    pub fn argument_list(&self) -> String {
        self.generic_parts
            .as_ref()
            .map_or_default(|parts| format!("<{}>", parts.args.join(", ")))
    }

    /// An argument left to inference.
    #[must_use]
    pub fn inferred() -> Self {
        Self {
            is_inferred: true,
            ..Self::raw("_")
        }
    }

    /// Whether an argument anywhere inside this type is left to inference: it
    /// names no instantiation of its own, so it is not a different one from
    /// another's.
    #[must_use]
    pub fn is_inferred(&self) -> bool {
        self.is_inferred
    }

    /// Whether `self` and `other` are known to be two Rust types.
    #[must_use]
    pub fn differs_from(&self, other: &Self) -> bool {
        self.text != other.text && !self.is_inferred && !other.is_inferred
    }

    /// The runtime carrier.
    #[must_use]
    pub fn erased() -> Self {
        Self::with_shape("SmeltUnknown", RustShape::Erased)
    }

    /// A concrete type built around `parts`, which it holds.
    #[must_use]
    pub fn composed<'a>(
        text: impl Into<String>,
        parts: impl IntoIterator<Item = &'a Self>,
    ) -> Self {
        Self::raw(text).holding(parts)
    }

    /// This type, recorded as holding what `parts` hold.
    #[must_use]
    pub fn holding<'a>(mut self, parts: impl IntoIterator<Item = &'a Self>) -> Self {
        for part in parts {
            self.holds_callable |= part.holds_callable;
            self.holds_carrier |= part.holds_carrier;
            self.spells_erased |= part.spells_erased;
            self.spells_type_param |= part.spells_type_param;
            self.is_inferred |= part.is_inferred;
        }
        self
    }

    /// This type, recorded as being built on the erased runtime carrier.
    #[must_use]
    pub fn on_carrier(mut self) -> Self {
        self.holds_carrier = true;
        self
    }

    /// What this type is.
    #[must_use]
    pub fn shape(&self) -> RustShape {
        self.shape
    }

    /// Whether a typed `dyn Fn` callable appears anywhere inside this type.
    #[must_use]
    pub fn holds_callable(&self) -> bool {
        self.holds_callable
    }

    /// Whether the erased runtime carrier appears anywhere inside this type.
    #[must_use]
    pub fn holds_carrier(&self) -> bool {
        self.holds_carrier
    }

    /// Whether the type spells an erased value anywhere inside it: the carrier,
    /// the erased callable, or a Python value of no static type. A type built on the carrier, such as a runtime
    /// container that uses it internally, does not.
    #[must_use]
    pub fn spells_erased(&self) -> bool {
        self.spells_erased
    }

    /// Whether the type spells a type parameter anywhere inside it.
    #[must_use]
    pub fn spells_type_param(&self) -> bool {
        self.spells_type_param
    }

    /// Returns the rendered source text for this type.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Consumes the type and returns its rendered source text.
    #[must_use]
    pub fn into_string(self) -> String {
        self.text
    }
}

impl From<String> for RustType {
    /// A concrete type holding no callable, from already-rendered text.
    fn from(text: String) -> Self {
        Self::raw(text)
    }
}

impl AsRef<str> for RustType {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

impl std::borrow::Borrow<str> for RustType {
    /// Lets a slice of types `join` into a comma-separated list.
    fn borrow(&self) -> &str {
        &self.text
    }
}

impl std::ops::Deref for RustType {
    type Target = str;

    /// The text, for the positions that splice it into a larger template.
    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for RustType {
    /// Writes the rendered type text.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod rust_type_tests {
    use super::*;

    #[test]
    fn a_callable_inside_a_composed_type_is_visible_from_outside() {
        let callable = RustType::with_shape("::std::rc::Rc<dyn Fn()>", RustShape::Callable);
        let list = RustType::composed("SmeltList<::std::rc::Rc<dyn Fn()>>", [&callable]);
        let optional = RustType::composed("Option<SmeltList<::std::rc::Rc<dyn Fn()>>>", [&list]);
        assert!(optional.holds_callable());
        assert_eq!(optional.shape(), RustShape::Concrete);
    }

    #[test]
    fn a_plain_type_holds_no_callable() {
        let item = RustType::raw("f64");
        assert!(!RustType::composed("SmeltList<f64>", [&item]).holds_callable());
        assert!(!RustType::erased().holds_callable());
        assert_eq!(RustType::erased().as_str(), "SmeltUnknown");
    }
}
