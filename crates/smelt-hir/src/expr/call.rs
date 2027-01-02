//! Closure expressions and their captures.

use serde::{Deserialize, Serialize};

use crate::ids::{BodyId, ItemId, LocalId, Span, Symbol, TypeId};

/// A parameter of a callable: a function item's or a closure expression's.
///
/// Lives with the expressions because a closure carries its parameter list
/// inline; function items above reuse the same declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Param {
    /// The name of the parameter.
    pub name: Symbol,
    /// The local variable ID for this parameter.
    pub local: LocalId,
    /// The type of the parameter.
    pub ty: TypeId,
    /// Source location of the parameter.
    pub span: Span,
}

/// A first-class closure expression with explicit captures.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosureExpr {
    /// Closure parameters in source order.
    pub params: Vec<Param>,
    /// Index of the rest parameter, if this closure declares one.
    pub rest: Option<usize>,
    /// Number of leading parameters a call may not omit (those before the
    /// first optional, defaulted or rest one). Not `Function.length`, which an
    /// optional `b?` does not stop: see the value's own `length`.
    pub required_params: Option<usize>,
    /// Return type produced by the closure body.
    pub return_ty: TypeId,
    /// Captured locals made visible to the closure body.
    pub captures: Vec<ClosureCapture>,
    /// HIR body containing the closure implementation.
    pub body: BodyId,
    /// Source function item when this closure is a bare function-item-as-value
    /// wrapper (e.g. passing `func1` directly as an argument), else `None`.
    ///
    /// JavaScript reference identity requires every reference to the same named
    /// function value to be the SAME runtime value. The frontend wraps a
    /// function item used as a value in a fresh forwarding closure per
    /// reference, so two references to `func1` would otherwise become two
    /// distinct closure values. Tagging the wrapper with its source item lets
    /// codegen cache one runtime wrapper per item so all references share it.
    /// User-written arrows like `(x) => func1(x)` keep `None` and retain fresh
    /// identity, matching JavaScript semantics.
    pub function_item: Option<ItemId>,
    /// JavaScript `Function.prototype.name` this closure value reports, set by
    /// the frontend (a declaration's own name, the binding or property name the
    /// spec's `NamedEvaluation` gives an anonymous function). `None` is the empty
    /// name, except that a function-item wrapper (`function_item`) reports its
    /// item's name, which MIR lowering fills in.
    pub name: Option<Symbol>,
    /// JavaScript `Function.prototype.length` this closure value reports.
    /// `None` reads the length off the parameters (`required_params`, else the
    /// rest index or arity).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<FunctionLength>,
    /// Where this closure's `this` comes from (see [`ClosureThis`]).
    pub this_binding: ClosureThis,
    /// Source span covering the closure expression.
    pub span: Span,
}

/// The JavaScript `Function.prototype.length` a closure value reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FunctionLength {
    /// Known where the closure is written: a source function's own (its
    /// parameters before the first initializer or rest; an optional `b?`
    /// counts, unlike in `required_params`), the class's constructor length for
    /// a class value, or a builtin's specified one (`parseInt` built as a
    /// one-parameter adapter reports `2`, see
    /// `smelt_stdlib::builtin_functions`).
    Declared(usize),
    /// The closure is what `target.bind(this, ..)` answers. Its first capture is
    /// the target, and its length is the target's, less the bound arguments and
    /// never below zero (ECMA-262 `Function.prototype.bind`); its name is
    /// `"bound "` and the target's.
    Bound {
        /// How many arguments the call binds after `this`.
        arguments: usize,
    },
}

/// One local captured by a closure expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClosureCapture {
    /// Source local in the enclosing body.
    pub source_local: LocalId,
    /// Local inside the closure body that receives this captured value.
    pub body_local: Option<LocalId>,
    /// Source symbol for diagnostics and codegen naming.
    pub symbol: Symbol,
    /// Captured value type.
    pub ty: TypeId,
    /// Capture ownership/mutability mode.
    pub mode: CaptureMode,
}

/// How a closure captures one local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptureMode {
    /// Shared immutable capture.
    ByRef,
    /// Mutable capture.
    ByMut,
    /// Moved value capture.
    ByValue,
}

/// Where a closure's JavaScript `this` comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClosureThis {
    /// A method or a builtin: the receiver its own call supplies (a plain
    /// call's is `undefined`).
    Own,
    /// As [`Self::Own`], for what `new` takes: a `function` declaration or
    /// expression, or a class. Only these own a `prototype`.
    Constructor,
    /// As [`Self::Constructor`], for a class made at each evaluation of its
    /// declaration: the closure is that class, which its first capture holds.
    MadeClass,
    /// An ARROW: none of its own; `ExprKind::ThisRead` in its body reads the
    /// receiver its enclosing function was called with.
    Lexical,
    /// A wrapper the compiler synthesizes for a function item used as a value:
    /// not a JavaScript function of its own -- the item is the function -- so
    /// the receiver its call supplies reaches the item untouched.
    Forwarded,
}
