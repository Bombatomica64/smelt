//! The view of a closed list of records as an enum with one case for each.
//!
//! ```ts
//! interface Named { name: string }
//! const pet = { name: "Rex", age: 3 };
//! const named: Named = pet;
//! ```
//!
//! ```text
//! #[derive(Clone)]
//! enum NamedSmeltView { Named(Rc<RefCell<NamedInner>>), Pet(Rc<RefCell<PetInner>>) }
//! impl NamedSmeltView {
//!     fn name(&self) -> Ref<'_, JsString> { match self { Self::Named(..) => .., Self::Pet(..) => .. } }
//! }
//! struct Named(NamedSmeltView);
//! ```
//!
//! The records behind a view are known when none of them has type parameters: they are
//! the target itself, its implementors and the classes read as objects. Rust then sees
//! through every read, which a trait object hides from it. A generic record has a cell
//! type for each list of type arguments, and a view of one stays a trait object
//! ([`super::view_trait_declaration`]).
//!
//! Both have the same methods. A method that hands the object on takes the view itself,
//! which for a trait object is `self: Rc<Self>`.

use std::fmt::Write as _;

use smelt_hir::Symbol;
use smelt_mir::Mir;

use crate::EmitError;
use crate::emitter::EmitContext;
use crate::rust::RustExpr;

/// The receiver of a trait object's method that takes the handle.
const SHARED_SELF: &str = "self: ::std::rc::Rc<Self>";

/// The name an arm gives the cell it matched.
const CELL: &str = "smelt_viewed";

/// A method of a view, as the trait declares it or one record answers it.
pub(crate) struct Method {
    /// Up to the body.
    pub(crate) signature: String,
    /// The body, without its braces.
    pub(crate) body: String,
}

impl Method {
    /// The method `signature` with the body `body`.
    pub(crate) const fn new(signature: String, body: String) -> Self {
        Self { signature, body }
    }

    /// The whole item.
    pub(crate) fn item(&self) -> String {
        format!("{} {{ {} }}", self.signature, self.body)
    }
}

/// A method a view has, with what a record that says nothing of it does.
pub(crate) struct Declared {
    /// Up to the body.
    signature: String,
    /// The body of the default, without its braces.
    default: Option<String>,
}

impl Declared {
    /// The method `signature` every record answers.
    pub(crate) fn required(signature: impl Into<String>) -> Self {
        Self {
            signature: signature.into(),
            default: None,
        }
    }

    /// The method that is `default` where a record does not have its own.
    pub(crate) fn with_default(default: Method) -> Self {
        Self {
            signature: default.signature,
            default: Some(default.body),
        }
    }

    /// The method in the declaration of a trait.
    pub(crate) fn item(&self) -> String {
        self.default.as_ref().map_or_else(
            || format!("{};", self.signature),
            |body| format!("{} {{ {body} }}", self.signature),
        )
    }

    /// The method of the enum whose cases are `cases`.
    fn matched(&self, cases: &[Case]) -> Result<String, EmitError> {
        let name = method_name(&self.signature);
        let mut arms = String::new();
        let mut unanswered = false;
        for case in cases {
            let Some(found) = case
                .methods
                .iter()
                .find(|method| method_name(&method.signature) == name)
            else {
                unanswered = true;
                continue;
            };
            let body = &found.body;
            let bound = if body.contains(CELL) { CELL } else { "_" };
            // An expression is an arm by itself, which reads as one would write it.
            let block = body.contains("; ") || body.ends_with([';', '}']);
            let arm = if block {
                format!("{{ {body} }}")
            } else {
                format!("{body},")
            };
            let _ = write!(arms, " Self::{}({bound}) => {arm}", case.name);
        }
        let signature = self.signature.replace(SHARED_SELF, "self");
        if !unanswered {
            return Ok(format!("{signature} {{ match self {{{arms} }} }}"));
        }
        let default = self.default.as_ref().ok_or_else(|| {
            EmitError::new("a record behind a view does not answer one of its methods")
        })?;
        Ok(if arms.is_empty() {
            format!("{signature} {{ {default} }}")
        } else {
            format!("{signature} {{ match self {{{arms} _ => {{ {default} }} }} }}")
        })
    }
}

/// The name of the method `signature` declares.
fn method_name(signature: &str) -> &str {
    signature.split('(').next().unwrap_or(signature)
}

/// A record behind a view.
pub(crate) struct Case {
    /// The name of its case: the record's Rust type.
    pub(crate) name: String,
    /// The Rust type its `Rc` holds.
    pub(crate) cell: String,
    /// How it answers the view's methods, its cell being `smelt_viewed`.
    pub(crate) methods: Vec<Method>,
}

/// The declaration of the view `name` over `cases`.
pub(crate) fn enum_text(
    name: &str,
    declared: &[Declared],
    cases: &[Case],
) -> Result<String, EmitError> {
    let variants = cases
        .iter()
        .map(|case| format!("{}(::std::rc::Rc<{}>)", case.name, case.cell))
        .collect::<Vec<_>>()
        .join(", ");
    let methods = declared
        .iter()
        .map(|method| Ok(format!("    {}\n", method.matched(cases)?)))
        .collect::<Result<String, EmitError>>()?;
    Ok(format!(
        "#[derive(Clone)]\nenum {name} {{ {variants} }}\n#[allow(dead_code, non_snake_case)]\nimpl {name} {{\n{methods}}}"
    ))
}

/// The methods every enum has, beside those of the trait: what `Rc` answers of a trait
/// object.
pub(crate) fn shared_methods(counts: bool) -> Vec<Declared> {
    let mut methods = vec![Declared::required("fn smelt_address(&self) -> usize")];
    if counts {
        methods.push(Declared::required("fn smelt_handles(&self) -> usize"));
    }
    methods
}

/// [`shared_methods`] of one case.
pub(crate) fn shared_method_bodies(counts: bool) -> Vec<Method> {
    let mut methods = vec![Method::new(
        "fn smelt_address(&self) -> usize".to_owned(),
        format!("::std::rc::Rc::as_ptr({CELL}).cast::<()>() as usize"),
    )];
    if counts {
        methods.push(Method::new(
            "fn smelt_handles(&self) -> usize".to_owned(),
            format!("::std::rc::Rc::strong_count({CELL})"),
        ));
    }
    methods
}

/// How the body of a view's method names the cell of the record it is for.
pub(crate) struct ViewedCell {
    /// A reference to the cell.
    pub(crate) place: &'static str,
    /// The cell as the receiver of a field access.
    pub(crate) object: &'static str,
    /// The cell borrowed, and borrowed to be written.
    pub(crate) borrows: (&'static str, &'static str),
    /// The attempt to borrow it.
    pub(crate) try_borrow: &'static str,
    /// What comes before the name of another method of the view, called for the cell.
    path: String,
    /// Whether the cell is that call's first argument.
    named: bool,
}

impl ViewedCell {
    /// The cell in the `impl` of the trait `view`. A method `taken` has the handle.
    fn of_trait(view: &str, taken: bool) -> Self {
        let (place, borrows) = if taken {
            (
                "&*self",
                (
                    "::std::cell::RefCell::borrow(&self)",
                    "::std::cell::RefCell::borrow_mut(&self)",
                ),
            )
        } else {
            (
                "self",
                (
                    "::std::cell::RefCell::borrow(self)",
                    "::std::cell::RefCell::borrow_mut(self)",
                ),
            )
        };
        Self {
            place,
            object: "self",
            borrows,
            try_borrow: "::std::cell::RefCell::try_borrow(self)",
            path: format!("{view}::"),
            named: true,
        }
    }

    /// The cell in the arm of the case `name`, whose method lends.
    fn of_case(name: &str) -> Self {
        Self {
            place: "&**smelt_viewed",
            object: "smelt_viewed",
            borrows: ("smelt_viewed.borrow()", "smelt_viewed.borrow_mut()"),
            try_borrow: "smelt_viewed.try_borrow()",
            path: format!("Self::{name}(smelt_viewed.clone())."),
            named: false,
        }
    }

    /// The call of the view's method `store`, which stores `value`
    /// (`crate::stray_storage::store_method`).
    pub(crate) fn store_call(&self, store: &str, value: &str) -> String {
        let cell = if self.named { self.place } else { "" };
        let separator = if self.named { ", " } else { "" };
        format!("{}{store}({cell}{separator}smelt_cell, {value})", self.path)
    }
}

/// Where the text of a view's method goes.
#[derive(Clone, Copy)]
pub(crate) enum Form<'text> {
    /// The trait of this name, whose handle is a trait object.
    Trait(&'text str),
    /// The case of this name of the enum.
    Case(&'text str),
}

impl Form<'_> {
    /// How a method names the cell; `taken` when a trait's method takes the handle.
    pub(crate) fn cell(self, taken: bool) -> ViewedCell {
        match self {
            Self::Trait(view) => ViewedCell::of_trait(view, taken),
            Self::Case(name) => ViewedCell::of_case(name),
        }
    }

    /// The `Rc` in a method that takes the handle.
    pub(crate) const fn handle(self) -> &'static str {
        match self {
            Self::Trait(_) => "self",
            Self::Case(_) => CELL,
        }
    }

    /// The `Rc` in an accessor of a property the object answers by code, the receiver
    /// of that accessor and how long what it answers may live. A trait object hands on
    /// its handle only from a method that takes it.
    pub(crate) const fn object(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Trait(_) => ("self", SHARED_SELF, "'static"),
            Self::Case(_) => ("smelt_viewed.clone()", "&self", "'_"),
        }
    }
}

/// `cell`, the `Rc` of an object of the record `record`, as what a handle of the
/// record `seen` holds: the case of its enum, or the `Rc` itself.
pub(crate) fn held_text(
    context: &EmitContext,
    record: Symbol,
    seen: Symbol,
    cell: &str,
) -> Result<String, EmitError> {
    if !context.structural_views().is_closed(seen) {
        return Ok(cell.to_owned());
    }
    Ok(case_text(
        context.names().type_name(seen)?.as_str(),
        context.names().type_name(record)?.as_str(),
        cell,
    ))
}

/// What the handle of a new object of the record `record` holds, whose cell has the
/// content `inner`.
pub(crate) fn new_cell(
    context: &EmitContext,
    record: Symbol,
    inner: &str,
) -> Result<String, EmitError> {
    let cell = crate::record_cell::new_shared_cell(context, record, inner);
    held_text(context, record, record, &cell)
}

/// The case `name` of the enum of the view `target`, holding `cell`.
pub(crate) fn case_text(target: &str, name: &str, cell: &str) -> String {
    format!("{}::{name}({cell})", super::view_trait_name(target))
}

/// The condition of an `if` that finds the object behind `handle`, a view as the record
/// `seen`, to be one of the record `record`, and the handle of `record` on it.
pub(crate) fn picked(
    context: &EmitContext,
    (seen, record): (Symbol, Symbol),
    handle: &str,
) -> Result<(String, String), EmitError> {
    let name = context.names().type_name(record)?.as_str();
    let (found, cell) = if context.structural_views().is_closed(seen) {
        let case = case_text(
            context.names().type_name(seen)?.as_str(),
            name,
            "smelt_cell",
        );
        (format!("let {case} = &{handle}.0"), "smelt_cell.clone()")
    } else {
        (
            format!(
                "let Ok(smelt_cell) = {handle}.0.clone().smelt_any().downcast::<{record_cell}>()",
                record_cell = crate::record_cell::cell_type(name, "")
            ),
            "smelt_cell",
        )
    };
    let own = held_text(context, record, record, cell)?;
    Ok((found, format!("{name}({own})")))
}

/// What the handle `handle` of the record `record` holds, as an `Rc` whose address is
/// the object's. It is a place where the handle holds one.
pub(crate) fn shared_cell(context: &EmitContext, record: Symbol, handle: &str) -> String {
    if context.structural_views().is_closed(record) {
        format!("{handle}.0.clone().smelt_any()")
    } else {
        format!("{handle}.0")
    }
}

/// The address of the object behind the handle `handle` of the record `record`, a
/// `usize`.
pub(crate) fn address_text(context: &EmitContext, record: Symbol, handle: &str) -> String {
    if context.structural_views().is_closed(record) {
        format!("{handle}.0.smelt_address()")
    } else {
        format!("::std::rc::Rc::as_ptr(&{handle}.0) as *const () as usize")
    }
}

/// What `handle`, an expression of the record `record`'s handle type, holds: its own
/// where nothing else has the handle, another count of it elsewhere.
///
/// Rust does not take apart a value whose type has a `Drop`, which the handle of some
/// records has.
pub(crate) fn held_by(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    handle: &RustExpr,
) -> RustExpr {
    let place = handle.read_in_place();
    if crate::reference_storage::handle_has_drop(mir, context, record) {
        RustExpr::chain(place.postfix(".0").into_string()).cloned_value()
    } else {
        place.part(0).cloned_value()
    }
}

/// Another handle on what `self`, a handle of the record `record`, holds.
pub(crate) fn cloned_handle(context: &EmitContext, record: Symbol) -> &'static str {
    if context.structural_views().is_closed(record) {
        "self.0.clone()"
    } else {
        "::std::rc::Rc::clone(&self.0)"
    }
}
