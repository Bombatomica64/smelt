//! The one table of operations HIR and MIR share.
//!
//! An operation is stated once here and both IRs expand it: the [`ExprKind`]
//! and `Rvalue` variant, the child walkers, the `dump-hir`/`dump-mir` text and,
//! for the transcribed group, the lowering between them. Adding an operation is
//! an entry here, its emission in `smelt-codegen-rust`, and its recognition in a
//! frontend.
//!
//! The technique is the X-macro: [`for_each_op!`] hands every entry to a
//! callback macro, and each consumer is a `macro_rules!` that destructures the
//! same grammar. Variant names and field names are the ones the emitter and the
//! frontends match on, so nothing downstream sees a difference from a
//! hand-written enum.
//!
//! # Entry grammar
//!
//! ```text
//! // What the operation does.
//! Name { field: kind, ... } fact(value)... => (display);
//! ```
//!
//! The descriptions are ordinary comments: a `///` is part of the entry for the
//! compiler, which hands the whole table to each of its many consumers.
//!
//! Field order is evaluation order. A unit operation omits the braces.
//!
//! | kind             | HIR field                 | MIR field                    |
//! |------------------|---------------------------|------------------------------|
//! | `one`            | `ExprId`                  | `Operand`                    |
//! | `opt`            | `Option<ExprId>`          | `Option<Operand>`            |
//! | `many`           | `Vec<ExprId>`             | `Vec<Operand>`               |
//! | `splice`         | `Vec<ListSpliceItem>`     | `Vec<MirListSpliceItem>`     |
//! | `symbol_pairs`   | `Vec<(Symbol, ExprId)>`   | `Vec<(Symbol, Operand)>`     |
//! | `{K}`            | `Vec<(K, ExprId)>`        | `Vec<(K, Operand)>`          |
//! | `[T]`            | `T`, carried unchanged    | `T`, carried unchanged       |
//! | `(sym "label")`  | `Symbol`                  | `Symbol`                     |
//! | `(ty)`           | `TypeId`                  | `TypeId`                     |
//!
//! # Facts
//!
//! A fact is a per-op statement written in terms of the op's fields, each bound
//! as a reference.
//!
//! * `fallible(condition)`: the op can throw a catchable error when `condition`
//!   holds. Lowering asks [`op_fallible!`] through `Rvalue::is_fallible` and
//!   gives such an op a call terminator, whose unwind edge is the only way a
//!   `try` the source wrote can see the throw; otherwise the op is a plain
//!   assignment.
//! * `call(text)`: how `dump-mir` names the op in its call-terminator form.
//! * `mutates(receiver)`: the `Option<&Operand>` the op writes through in place.
//! * `property(key)`: the key of the one property that `mutates` writes or deletes.
//!   Without it the op may change any.
//! * `updates_state(receiver)`: the operand whose runtime-modelled state the op
//!   changes behind a shared handle (a `RegExp`'s `lastIndex`), which a field
//!   read of a value of that type observes. Unlike `mutates`, the operand is not
//!   written in place, so it stays immutable to the MIR's own analyses.
//! * `fresh(condition)`: the result is a newly allocated list no one else holds.
//! * `runs(codes)`: the program code that evaluating the op may run, as a list of
//!   [`Runs`](crate::Runs) over its operands: a function it is handed, a getter, a
//!   `toString`, a listener.
//! * `stores(condition)`: the op writes an object, or state of the program, that
//!   `mutates` does not name: the bytes that a `DataView` shares, a date.
//! * `hidden(state)`: the op reads or moves state that no operand names: the `random`
//!   generator, the `clock`, the calls that `mocks` counted, the `receiver` of the
//!   call, the `exception` being handled, the `globals` of the host. It writes no
//!   object, so a field read before it needs no copy. But it keeps its place among the
//!   ops on the same state and those that `stores` (`DateSetNow`), and no pass may drop
//!   a draw that nothing reads.
//! * `changes(nothing)`: none of `mutates`, `updates_state`, `runs`, `stores` and
//!   `hidden`. An entry has to state one of the six, so that an op that is added does
//!   not pass for one that changes nothing.
//!
//!   `ExprKind::runs` and `Rvalue::runs` answer from the fact `runs`, for the order of
//!   evaluation (`volatile_locals`) and for what an analysis may keep (`ProgramCode`).
//! * `moves(line)`: how the op moves the values it is given, as the type of a
//!   function says it ([`crate::moves`]). `None`, and no fact, is an op that may
//!   do anything with them.
//!
//! A field may also state its role for list escape analysis, `name: kind @ROLE`,
//! with `ROLE` a constant of `operand_roles` or a parenthesised expression over
//! it. A field with no role is unmodelled, and the analysis treats it as an
//! escape.
//!
//! # Display
//!
//! `display` is an expression evaluated with each field rebound to its text: a
//! `String` for `one`, `(sym ..)` and `(ty)`, `Option<String>` for `opt`,
//! `Vec<String>` for `many`, `splice` and `symbol_pairs`, `Vec<(&K, String)>`
//! for `{K}`. A `[T]` field stays `&T`. The two IRs print a `(sym "label")` as
//! the symbol's name and as `label<id>` respectively. Where they print an
//! operation differently, `display` is `(hir: .., mir: ..)`.
//!
//! [`ExprKind`]: crate::ExprKind

/// Expands to the Rust type of an op field, for `operand` and `splice` the
/// IR's own operand and splice-item types.
#[macro_export]
macro_rules! op_field_ty {
    ($operand:ty, $splice:ty, one) => { $operand };
    ($operand:ty, $splice:ty, opt) => { Option<$operand> };
    ($operand:ty, $splice:ty, many) => { Vec<$operand> };
    ($operand:ty, $splice:ty, splice) => { Vec<$splice> };
    ($operand:ty, $splice:ty, symbol_pairs) => { Vec<($crate::Symbol, $operand)> };
    ($operand:ty, $splice:ty, { $key:ty }) => { Vec<($key, $operand)> };
    ($operand:ty, $splice:ty, [$data:ty]) => { $data };
    ($operand:ty, $splice:ty, (sym $label:literal)) => { $crate::Symbol };
    ($operand:ty, $splice:ty, (ty)) => { $crate::TypeId };
}

/// Selects the HIR text of an entry's display clause.
#[macro_export]
macro_rules! op_hir_display {
    ((hir: $hir:expr, mir: $mir:expr $(,)?)) => {
        $hir
    };
    (($both:expr)) => {
        $both
    };
}

/// Selects the MIR text of an entry's display clause.
#[macro_export]
macro_rules! op_mir_display {
    ((hir: $hir:expr, mir: $mir:expr $(,)?)) => {
        $mir
    };
    (($both:expr)) => {
        $both
    };
}

/// Expands to an entry's `fallible` condition; an entry without one cannot throw.
#[macro_export]
macro_rules! op_fallible {
    () => { false };
    (fallible ($condition:expr) $($rest:tt)*) => { $condition };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_fallible!($($rest)*) };
}

/// Expands to an entry's `call` name; only an op that can throw needs one.
#[macro_export]
macro_rules! op_call_text {
    () => { "@infallible_op".to_owned() };
    (call ($text:expr) $($rest:tt)*) => { $text };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_call_text!($($rest)*) };
}

/// Expands to an entry's `mutates` receiver; by default an op mutates nothing.
#[macro_export]
macro_rules! op_mutates {
    () => { None };
    (mutates ($receiver:expr) $($rest:tt)*) => { $receiver };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_mutates!($($rest)*) };
}

/// Expands to the key an entry's `property` names; by default an op that mutates its
/// receiver may change any part of it.
#[macro_export]
macro_rules! op_property {
    () => { None };
    (property ($key:expr) $($rest:tt)*) => { Some($key) };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_property!($($rest)*) };
}

/// Expands to an entry's `updates_state` receiver as an `Option` of a reference; by
/// default an op changes no receiver's state.
#[macro_export]
macro_rules! op_updates_state {
    () => { None };
    (updates_state ($receiver:expr) $($rest:tt)*) => { Some($receiver) };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_updates_state!($($rest)*) };
}

/// Expands to an entry's `fresh` condition; by default a result is not provably
/// fresh.
#[macro_export]
macro_rules! op_fresh {
    () => { false };
    (fresh ($condition:expr) $($rest:tt)*) => { $condition };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_fresh!($($rest)*) };
}

/// Expands to an entry's `runs`, a `Vec<Runs<_>>`; by default an op runs no program
/// code. `Runs` and `Conversion` are to be in scope.
#[macro_export]
macro_rules! op_runs {
    () => { Vec::new() };
    (runs ($codes:expr) $($rest:tt)*) => { $codes };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_runs!($($rest)*) };
}

/// Expands to an entry's `stores` condition; by default an op writes only the
/// object that `mutates` or `updates_state` names.
#[macro_export]
macro_rules! op_stores {
    () => { false };
    (stores ($condition:expr) $($rest:tt)*) => { $condition };
    ($other:ident $value:tt $($rest:tt)*) => { $crate::op_stores!($($rest)*) };
}

/// Refuses an entry that does not say what the op changes: one of `mutates`,
/// `updates_state`, `runs`, `stores`, `hidden` and `changes(nothing)`.
#[macro_export]
macro_rules! op_says_what_it_changes {
    ($op:ident) => {
        compile_error!(concat!(stringify!($op), " does not say what it changes; see `op_table.rs`"));
    };
    ($op:ident mutates $($rest:tt)*) => {};
    ($op:ident updates_state $($rest:tt)*) => {};
    ($op:ident runs $($rest:tt)*) => {};
    ($op:ident stores $($rest:tt)*) => {};
    ($op:ident hidden $($rest:tt)*) => {};
    ($op:ident changes (nothing) $($rest:tt)*) => {};
    ($op:ident $other:ident $value:tt $($rest:tt)*) => { $crate::op_says_what_it_changes!($op $($rest)*); };
}

/// Hands `callback` every operation, the transcribed group then the custom one.
#[macro_export]
macro_rules! for_each_op {
    ($callback:path) => {
        $crate::op_group_transcribed! { $crate::op_group_custom; $callback; }
    };
}

/// Hands `callback` the operations whose lowering is pure transcription.
#[macro_export]
macro_rules! for_each_transcribed_op {
    ($callback:path) => {
        $crate::op_group_transcribed! { $callback; }
    };
}

/// The operations whose lowering is pure transcription: every child is lowered
/// in field order and the result is one rvalue, assigned to a temporary or, when
/// the op can throw, carried by a call terminator.
///
/// `$($before)*` is forwarded ahead of the entries so the group can be appended
/// to entries a previous group already collected.
#[macro_export]
#[doc(hidden)]
macro_rules! op_group_transcribed {
    ($callback:path; $($before:tt)*) => {
        $callback! {
            $($before)*
            // Resume a generator once, optionally sending a value into its suspended yield.
            GeneratorNext {
                // Generator handle to resume.
                generator: one,
                // Optional value sent into the suspended yield expression.
                value: opt,
                // Protocol method used for this resumption.
                kind: [$crate::GeneratorResumeKind],
                // Whether the iterator is one of the language's own, an array's,
                // a `Map`'s or a `Set`'s, known where it is stepped.
                builtin: [bool],
            } runs(if *builtin { Vec::new() } else { vec![Runs::Anything] })
                moves(Some(Moves::new(&[Moved::Of(&[T, U, V]), V], MAP)))
                // The generator's body may throw, and a `try` around the
                // `.next()` that resumed it must see the throw. A built-in
                // iterator runs no program code, so its step cannot.
                fallible(!*builtin)
                call(format!("@generator_{kind:?}"))
                => (
                    format!(
                        "{kind:?} {generator}{}{}",
                        value.map_or_else(String::new, |value| format!(" with {value}")),
                        if *builtin { " builtin" } else { "" },
                    )
                );
            // Drain a synchronous generator into a fresh list (`[...gen]`,
            // `Array.from(gen)`). A throw from its body reaches the enclosing
            // `try`, as it does for `.next()`.
            GeneratorCollect {
                // Generator handle to drain.
                generator: one,
                // [`GeneratorNext`](Self::GeneratorNext)'s `builtin`.
                builtin: [bool],
            } runs(if *builtin { Vec::new() } else { vec![Runs::Anything] })
                moves(Some(Moves::new(&[Moved::Of(&[T, U, V])], LIST)))
                fallible(!*builtin)
                call("@generator_collect".to_owned())
                => (format!("generator_collect {generator}{}", if *builtin { " builtin" } else { "" }));
            // Take up to `count` values from a synchronous generator into a
            // fresh list, then close it (`IteratorClose`, its `return()`):
            // array destructuring without a rest element (`const [a, b] =
            // it`) reads only the elements it binds. A throw from the body or
            // from the close reaches the enclosing `try`. A built-in iterator
            // has no `return()`: it stays open, and a later read goes on.
            GeneratorTake {
                // Generator handle to take from.
                generator: one,
                // How many values the pattern binds.
                count: [usize],
                // [`GeneratorNext`](Self::GeneratorNext)'s `builtin`.
                builtin: [bool],
            } runs(if *builtin { Vec::new() } else { vec![Runs::Anything] })
                moves(Some(Moves::new(&[Moved::Of(&[T, U, V])], LIST)))
                fallible(!*builtin)
                call("@generator_take".to_owned())
                => (format!("generator_take {generator} {count}{}", if *builtin { " builtin" } else { "" }));
            // A hand-written iterator object as the generator carrier
            // (`SmeltGenerator::from_protocol`): each resume command calls the
            // iterator's own protocol method, so `next(v)`, `return(v)` and
            // `throw(e)` reach it as JavaScript's consumers and `yield*` send
            // them. Every method operand is a closure answering the step
            // `IteratorResult<T, R>`; the op's type is the carrier
            // `Iterator<T, R, N>`.
            GeneratorFromProtocol {
                // The adapted object (`===` sees the carrier as it), when the
                // iterator is one; an object literal's closures have none.
                source: opt,
                // `() => it.next()`.
                next: one,
                // `(sent: N) => it.next(sent)`, when `next` declares a parameter.
                next_with: opt,
                // `() => it.return()`, when the iterator has `return`.
                close: opt,
                // `(value: R) => it.return(value)`, when `return` declares a parameter.
                close_with: opt,
                // `(error: unknown) => it.throw(error)`, when the iterator has `throw`.
                throw_with: opt,
            } changes(nothing)
                => (format!(
                    "generator_from_protocol {next} with={} return={} return_with={} throw={} source={}",
                    next_with.unwrap_or_default(),
                    close.unwrap_or_default(),
                    close_with.unwrap_or_default(),
                    throw_with.unwrap_or_default(),
                    source.unwrap_or_default()
                ));
            // Test whether a generator resume result represents completion.
            GeneratorDone {
                // Resume result to inspect.
                result: one,
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("done {result}"));
            // Whether a synchronous generator's body has been entered: false
            // for a generator neither resumed nor completed yet (Python's
            // just-started generator, which refuses a non-`None` `send`).
            GeneratorStarted {
                // Generator handle to inspect.
                generator: one,
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("started {generator}"));
            // Extract the yielded or returned value from a generator resume result.
            GeneratorValue {
                // Resume result whose payload is extracted.
                result: one,
            } changes(nothing)
                moves(Some(Moves::new(&[Moved::Of(&[T, T])], T)))
                => (format!("value {result}"));
            // Build the step `{ value, done: false }` of the iterator protocol:
            // the `IteratorResult<T, R>` that yields `value` (typed at `T`).
            GeneratorYielded {
                // The yielded value.
                value: one,
            } changes(nothing)
                moves(Some(Moves::new(&[T], Moved::Of(&[T, READ]))))
                => (format!("yielded {value}"));
            // Build the step `{ value, done: true }` of the iterator protocol:
            // the `IteratorResult<T, R>` that completes with `value` (typed at
            // `R`). A completion whose `R` is `undefined` evaluates `value`
            // for its effects and carries nothing; `None` is `{ done: true }`.
            GeneratorCompleted {
                // The completion value, when the step spells one.
                value: opt,
            } changes(nothing)
                => (
                    value.map_or_else(
                        || "completed".to_owned(),
                        |value| format!("completed {value}"),
                    )
                );
            // Read the JavaScript `this` receiver installed by the active call.
            //
            // A plain function or function expression has no lexical receiver: in
            // JavaScript its `this` is supplied by the CALL, not by the definition
            // site. Smelt models that with a dynamically scoped receiver channel --
            // [`ExprKind::BindThis`] installs a receiver for the duration of one call
            // and this expression reads whatever the innermost active call installed,
            // answering `undefined` for a plain (receiver-less) invocation. Arrow
            // functions never produce this expression: they capture the enclosing
            // function's `this` local lexically, exactly as the source does.
            ThisRead hidden(receiver)
                => ("this".to_owned());
            // What a method field of an object literal holds until the
            // literal's own method is stored into it: the field type's
            // default value. A literal whose method reads its own `this` is
            // built with this placeholder in each such field and has the
            // method closure, which captures the built record as its `this`,
            // stored right after (`docs/design/record-identity.md`, bound
            // methods). Nothing reads the placeholder.
            MethodPlaceholder changes(nothing)
                => ("method_placeholder".to_owned());
            // The getter or the setter of a property of an object literal: a
            // value of the record's accessor field
            // (`Crate::accessor_fields`), either in the literal itself or
            // stored into it right after.
            //
            // It states what the function is for. A property can hold a
            // function VALUE of the same signature (`{ v: () => 5 }` beside
            // `{ get v() { return 5; } }`), so its type cannot tell.
            AccessorFunction {
                // Which half of the property it is.
                half: [$crate::AccessorHalf],
                // The function type of that half: `() => T` or `(value: T) => void`
                // for a field of type `T`.
                slot: (ty),
                // The function.
                function: one,
            } changes(nothing)
                => (format!("accessor_{half} {function} : {slot}"));
            // Run the accessor of a property about to be written.
            //
            // Its setter takes the value; a property with only a getter throws.
            // Answers whether the property holds a value instead: the write is
            // then still to be made. MIR lowering puts this before such a write
            // inside a `try` (`lower::passes::erased_reads`), so that the throw
            // has the handler's unwind edge.
            AccessorSet {
                // The object written to.
                receiver: one,
                // The property.
                field: (sym "field"),
                // The value written.
                value: one,
            }
                runs(vec![Runs::Anything])
                => (format!("accessor_set {receiver}.{field} = {value}"));
            // Run the accessor of a property about to be written by its key, of an
            // erased value or a record, whose type does not say that it has one.
            // Otherwise as [`Rvalue::AccessorSet`].
            KeyedAccessorSet {
                // The object written to.
                receiver: one,
                // The key of the property.
                key: one,
                // The value written.
                value: one,
            }
                runs(vec![Runs::Anything])
                => (format!("accessor_set {receiver}[{key}] = {value}"));
            // Check the current receiver before a Promise static creates a
            // capability. Primitive receivers, non-constructors and constructors
            // that fail to provide the resolving functions throw a `TypeError`.
            RequirePromiseReceiver {
                // The builtin's name in the `TypeError` message
                // (`PromiseResolve`, `Promise.all`).
                builtin: [String],
            } hidden(receiver)
                => (format!("require_promise_receiver {builtin}"));
            // Bind a receiver to a callable, yielding `Function.prototype.bind`'s value.
            //
            // The result is a callable that, when invoked, installs `receiver` as the
            // `this` seen by [`ExprKind::ThisRead`] in the callee body and restores the
            // previous binding afterwards. This is the single representation behind all
            // three JavaScript spellings that supply a receiver: `object.method(..)`,
            // `fn.call(thisArg, ..)`, and `fn.apply(thisArg, argsArray)`.
            BindThis {
                // The callable whose receiver is being bound.
                callee: one,
                // The receiver value the callee's `this` resolves to.
                receiver: one,
            } changes(nothing)
                => (format!("bind_this {callee}, {receiver}"));
            // [`ExprKind::BindThis`] with the CURRENT function's own `this` as the
            // receiver: `fn.apply(this, args)` / `fn.call(this, ..)` forwarding the
            // receiver the enclosing function was called with (es-toolkit's
            // `throttle`). The receiver is the one the frame took at entry, read
            // where it is installed, so it needs no value of its own.
            BindOwnThis {
                // The callable whose receiver is being bound.
                callee: one,
            } changes(nothing)
                => (format!("bind_this {callee}, this"));
            // JavaScript `new callee(args)` where `callee` is a function VALUE — the
            // `[[Construct]]` operation, not a call.
            //
            // Every non-arrow JavaScript function is a constructor, and constructing
            // through one is observably different from calling it: an object is
            // allocated whose prototype link is the callee's own `prototype` property,
            // the callee runs with that object as its `this`, and the result is the
            // callee's return value only when that value is an object — otherwise the
            // allocated object. All three are what make `new f() instanceof g` answer
            // anything but `false`, so a plain [`ExprKind::ClosureCall`] cannot stand
            // in for this node.
            Construct {
                // The function value being constructed through.
                callee: one,
                // The spelled constructor arguments.
                args: many,
            }
                runs(vec![Runs::Anything])
                => (format!("construct {callee}({})", args.join(", ")));
            // [`ExprKind::Construct`] with its arguments as one list: `new
            // callee(...args)`, whose number is known when it runs.
            ConstructSpread {
                // The function value being constructed through.
                callee: one,
                // The list of the constructor arguments.
                args: one,
            }
                runs(vec![Runs::Anything])
                => (format!("construct {callee}(...{args})"));
            // JavaScript `new value.constructor(args)` on an erased `value`: a new
            // object of the kind `value` is, an array for an array, whose
            // constructor Smelt need not hold as a value.
            ConstructLike {
                // The value whose constructor is read.
                value: one,
                // The spelled constructor arguments.
                args: many,
            }
                runs(vec![Runs::Anything])
                => (format!("construct_like {value}({})", args.join(", ")));
            // Call a closure value with a runtime argument vector from spread syntax.
            ClosureCallSpread {
                // Closure value to call.
                callee: one @CALLED,
                // Runtime argument list.
                args: one @CALLED,
            }
                runs(vec![Runs::Invokes(callee, None)])
                => (format!("closure_call {callee}(...{args})"));
            // Call a function value whose whole signature is one rest parameter,
            // with that rest list written out: `items` are its elements. Packed
            // by a frontend; see `RestCallFusion`.
            ClosureCallRest {
                // Closure value to call.
                callee: one @CALLED,
                // The elements of the rest list.
                items: many @CALLED,
            }
                runs(vec![Runs::Invokes(callee, None)])
                => (format!("closure_call {callee}(rest {})", items.join(", ")));
            // Read a field through a TypeScript optional-chain receiver.
            OptionalField {
                // Receiver operand, either `T` or `Option<T>`.
                receiver: one,
                // Field name to read when the receiver is present.
                field: (sym "field"),
            } runs(vec![Runs::Member(receiver, *field)])
                => (format!("{receiver}?.{field}"));
            // Read an index through a TypeScript optional-chain receiver.
            OptionalIndex {
                // Receiver operand, either an indexable `T` or `Option<T>`.
                receiver: one @RECV,
                // Index operand used when the receiver is present.
                index: one,
                // Whether a negative index counts from the end (`.at(-1)`, Python)
                // or addresses no slot (`xs[-1]` in JavaScript).
                from_end: [bool],
            } runs(vec![Runs::Element(receiver, index), Runs::Names(receiver, index)])
                => ({ let _ = from_end; format!("{receiver}?.[{index}]") });
            // Compute the length of a value.
            Len {
                // The value measured.
                operand: one @RECV,
            } runs(vec![Runs::Length(operand)])
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("len {operand}"));
            // Whether a string, list or set has no element. No frontend
            // produces it: MIR's `EmptyTests` rewrites a comparison of a
            // [`Len`](Self::Len) with zero into it.
            IsEmpty {
                // The value tested.
                operand: one @RECV,
                // Whether the test is for at least one element instead.
                negated: [bool],
            } runs(vec![Runs::Length(operand)])
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("{} {operand}", if *negated { "is_not_empty" } else { "is_empty" }));
            // Read JavaScript `Function.prototype.name` off a function value.
            FunctionName {
                // The function whose name is read.
                operand: one @RECV,
            } changes(nothing)
                => (format!("function_name {operand}"));
            // A function value that answers to another function's name:
            // Python's `functools.wraps(source)(function)`. The value is
            // `function` itself, which has no name of its own.
            FunctionNamedAs {
                // The function named.
                function: one,
                // The function whose name it takes.
                source: one @RECV,
            } changes(nothing)
                => (format!("function_named_as {function}, {source}"));
            // Compute the absolute value of an integer or floating-point number.
            NumericAbs {
                // The numeric value.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("numeric_abs {operand}"));
            // Round a floating-point value with a standard numeric operation.
            NumericRound {
                // Operation to apply.
                op: [$crate::NumericRoundOp],
                // Numeric operand to round.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("numeric_{op} {operand}"));
            // Compute the minimum or maximum of floating-point operands.
            NumericExtrema {
                // Operation to apply.
                op: [$crate::NumericExtremaOp],
                // Numeric operands to compare.
                args: many @READ,
                // Optional numeric list reduced alongside `args`, produced when the
                // source spreads a list into `Math.max`/`Math.min`
                // (e.g. `Math.max(...values)`). The reduction folds every element of
                // this list with the scalar `args` using the same extrema operation.
                spread: opt @RECV,
            } runs(vec![Runs::converts(args.iter().chain(spread))])
                => (
                    format!(
                        "numeric_{op} {}{}",
                        args.join(", "),
                        spread.map_or_else(String::new, |spread| format!(" ...{spread}"))
                    )
                );
            // Compute the Euclidean norm of floating-point operands.
            NumericHypot {
                // Numeric operands to combine. A list is all its elements.
                args: many,
            } runs(vec![Runs::converts(args)])
                => (format!("numeric_hypot {}", args.join(", ")));
            // Test a numeric value with a numeric predicate.
            NumericPredicate {
                // Predicate to apply.
                op: [$crate::NumericPredicateOp],
                // Numeric operand to test.
                operand: one @READ,
            } runs(vec![Runs::converts([operand])])
                => (format!("numeric_{op} {operand}"));
            // Apply a direct unary numeric function.
            NumericUnaryFunc {
                // Operation to apply.
                op: [$crate::NumericUnaryFuncOp],
                // Numeric operand to transform.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("numeric_{op} {operand}"));
            // Raise a floating-point base to a floating-point exponent.
            NumericPow {
                // Base operand.
                base: one,
                // Exponent operand.
                exponent: one,
            } runs(vec![Runs::converts([base, exponent])])
                => (format!("numeric_pow {base}, {exponent}"));
            // Compute the arctangent of two numeric coordinates.
            NumericAtan2 {
                // Y coordinate.
                y: one,
                // X coordinate.
                x: one,
            } runs(vec![Runs::converts([y, x])])
                => (format!("numeric_atan2 {y}, {x}"));
            // Generate a pseudo-random floating-point value in the half-open range `[0, 1)`.
            NumericRandom hidden(random)
                => ("numeric_random".to_owned());
            // Generate a pseudo-random integer in an inclusive range.
            NumericRandomInt {
                // Inclusive lower bound.
                start: one,
                // Inclusive upper bound.
                end: one,
            } runs(vec![Runs::converts([start, end])])
                hidden(random)
                => (format!("numeric_random_int {start}, {end}"));
            // Convert a numeric value to a string with a numeric radix.
            NumericToStringRadix {
                // Numeric operand.
                operand: one,
                // Numeric radix operand.
                radix: one,
            } runs(vec![Runs::converts([operand, radix])])
                => (format!("numeric_to_string_radix {operand}, {radix}"));
            // Format a number with one of `Number.prototype`'s formatting
            // methods (`toFixed`, `toPrecision`, `toExponential`, `toString(radix)`).
            //
            // An argument outside the method's range is a `RangeError`. The op
            // tests for it unless the frontend proved the argument is absent or
            // a constant inside that range.
            NumericFormat {
                // Which method.
                method: [$crate::NumericFormatMethod],
                // The numeric receiver.
                operand: one,
                // The digit count (or radix), when written.
                digits: opt,
                // Whether the argument can fall outside the method's range.
                digits_checked: [bool],
            } runs(vec![Runs::converts([operand].into_iter().chain(digits))])
                => (format!("numeric_format {} {operand}, {digits:?} checked={digits_checked:?}", method.js_name()));
            // Parse an integer from a string with a JavaScript-style numeric radix.
            ParseIntRadix {
                // String operand.
                operand: one,
                // Numeric radix operand.
                radix: one,
            } runs(vec![Runs::converts([operand, radix])])
                => (format!("parse_int_radix {operand}, {radix}"));
            // Convert a primitive value to another primitive type.
            PrimitiveCast {
                // Conversion operation to apply.
                op: [$crate::PrimitiveCastOp],
                // Primitive operand to convert.
                operand: one,
            } runs(vec![Runs::Converts(if matches!(op, $crate::PrimitiveCastOp::ToBool) { Conversion::Truth } else { Conversion::Primitive }, vec![operand])])
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("primitive_cast_{op} {operand}"));
            // Change the case of a string value.
            StringCase {
                // Operation to apply to the string.
                op: [$crate::StringCaseOp],
                // String operand to transform.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("string_{op} {operand}"));
            // `String.prototype.isWellFormed`: whether a JavaScript string
            // holds no lone surrogate.
            StringIsWellFormed {
                // String operand to test.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("string_is_well_formed {operand}"));
            // `String.prototype.toWellFormed`: a JavaScript string with each
            // lone surrogate replaced by U+FFFD.
            StringToWellFormed {
                // String operand to repair.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("string_to_well_formed {operand}"));
            // Normalize a Unicode string value.
            StringNormalize {
                // Normalization form to apply.
                form: [$crate::StringNormalizeForm],
                // String operand to normalize.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("string_normalize_{form} {operand}"));
            // Normalize a string to a form only known at run time. A form that
            // is none of the four throws a `RangeError`; an absent one is NFC.
            StringNormalizeTo {
                // String operand to normalize.
                operand: one,
                // The name of the form.
                form: one,
            } runs(vec![Runs::converts([operand, form])])
                => (format!("string_normalize_to {operand}, {form}"));
            // JavaScript `Object.prototype.toString.call(operand)`: the classic
            // `"[object Tag]"` type probe. Resolves the tag from the erased value's
            // runtime variant and host identity markers (see the runtime
            // `smelt_object_to_string_tag` helper).
            ObjectToStringTag {
                // Erased value operand to probe.
                operand: one,
            } runs(vec![Runs::accessors([operand])])
                => (format!("object_to_string_tag {operand}"));
            // `value`, used where JavaScript needs an object: the receiver of
            // a member read, a callee, the source of an iteration.
            //
            // The frontend puts one around a value its source types as present
            // and that may be `undefined` at run time (a record read by a key
            // nothing proves present). An absent value throws the `TypeError`
            // JavaScript throws there; a present one is the result.
            PresentValue {
                // The value that may be absent: an optional, or an erased value.
                value: one,
                // The messages of the `TypeError`.
                message: [$crate::AbsentMessage],
            } changes(nothing)
                moves(Some(Moves::new(&[T], T)))
                => (format!("present {value} else {message}"));
            // Evaluate a `Symbol(d)` call: a symbol no other evaluation returns.
            //
            // `base` is the call site's `symbol` constant. The first
            // evaluation answers it, so a key folded from the site statically
            // (a module-level `const K = Symbol()`, evaluated once) still
            // names the same property; every later evaluation answers a fresh
            // symbol, so `mk() !== mk()` as in JavaScript.
            SymbolUnique {
                // The call site's symbol constant.
                base: one,
            } changes(nothing)
                => (format!("symbol_unique {base}"));
            // JavaScript `symbol.description`: the text a symbol was created
            // with, or `undefined` for a `Symbol()` made without one.
            SymbolDescription {
                // Symbol operand to read.
                operand: one,
            } changes(nothing)
                => (format!("symbol_description {operand}"));
            // JavaScript `Symbol.for(key)` with a key known only at run time:
            // the registry symbol for that key. Registry symbols are interned
            // by key, so it is the symbol a literal `Symbol.for("<key>")`
            // folds to, and every evaluation with an equal key answers it.
            SymbolFor {
                // String key to look up.
                key: one,
            } runs(vec![Runs::converts([key])])
                => (format!("symbol_for {key}"));
            // JavaScript `Symbol(description)` with a description known only
            // at run time: the symbol of the call site `site` (a `symbol`
            // constant spelled without a description) carrying that
            // description. `SymbolUnique` over it makes each evaluation fresh.
            SymbolDescribed {
                // String description of the new symbol.
                description: one,
                // The call site's symbol constant.
                site: one,
            } runs(vec![Runs::converts([description])])
                => (format!("symbol_described {description} {site}"));
            // JavaScript `Symbol.keyFor(symbol)`: the key a registry symbol
            // was made with, or `undefined` for any other symbol.
            SymbolKeyFor {
                // Symbol operand to read.
                operand: one,
            } changes(nothing)
                => (format!("symbol_key_for {operand}"));
            // Deep-copy a value graph with fresh identities (`structuredClone(x)`).
            // An erased operand is copied by the runtime `smelt_structured_clone`,
            // which keeps host markers; a typed one through its type's
            // `SmeltStructuredClone` impl (`emitter::structured_clone`), keeping its
            // type and its shared references.
            //
            // A value that holds a function cannot be cloned (a `DataCloneError`),
            // so the op is fallible when the operand's type can hold one.
            StructuredClone {
                // Value operand to deep-clone.
                operand: one @READ,
                // The operand is typed, not the erased carrier.
                typed: [bool],
                // The operand's type can hold a function.
                can_throw: [bool],
            } runs(vec![Runs::own_getters([operand])])
                moves(typed.then_some(Moves::new(&[T], T)))
                fallible(*can_throw)
                call(format!("@structured_clone"))
                => (format!("structured_clone {operand} typed={typed:?} throws={can_throw:?}"));
            // `x.toLocaleString(locale?)` on a number: grouped digits with at most
            // three fraction digits, in the separators of `locale` (the runtime's
            // default `en-US` when absent; see `smelt_number_to_locale_string`).
            NumberToLocaleString {
                // The numeric receiver.
                operand: one,
                // The locale tag, when written.
                locale: opt,
            } runs(vec![Runs::converts([operand].into_iter().chain(locale))])
                => (format!("number_to_locale_string {operand} {locale:?}"));
            // Trim whitespace from a string value.
            StringTrim {
                // Which side of the string to trim.
                side: [$crate::StringTrimSide],
                // String operand to trim.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("string_trim_{side} {operand}"));
            // JavaScript `left.localeCompare(right)` with no locale/option arguments:
            // collate two strings, answering a negative / zero / positive number. The
            // modeled collation levels are documented on the runtime
            // `smelt_locale_compare` helper.
            StringLocaleCompare {
                // Receiver string.
                left: one,
                // String compared against the receiver.
                right: one,
            } runs(vec![Runs::converts([left, right])])
                => (
                    hir: format!("string_locale_compare {left} {right}"),
                    mir: format!("string_locale_compare {left}, {right}"),
                );
            // Test whether a string has a prefix or suffix.
            StringAffix {
                // Affix operation to apply.
                op: [$crate::StringAffixOp],
                // String value to search in.
                haystack: one,
                // Affix to search for.
                needle: one,
            } runs(vec![Runs::converts([haystack, needle])])
                => (format!("string_{op} {haystack}, {needle}"));
            // Find a substring index in a string, returning -1 when absent.
            StringSearch {
                // Search operation to apply.
                op: [$crate::StringSearchOp],
                // String value to search in.
                haystack: one,
                // Substring to search for.
                needle: one,
                // Optional JavaScript `fromIndex` position.
                from_index: opt,
            } runs(vec![Runs::converts([haystack, needle].into_iter().chain(from_index))])
                => (
                    {
                        let base = format!("string_{op} {haystack}, {needle}");
                        from_index.map_or_else(|| base.clone(), |index| format!("{base}, {index}"))
                    }
                );
            // Replace literal string matches with a literal replacement string.
            StringReplace {
                // Replacement operation to apply.
                op: [$crate::StringReplaceOp],
                // String value to transform.
                haystack: one,
                // Literal pattern to replace.
                pattern: one,
                // Literal replacement value.
                replacement: one,
            }
                updates_state(pattern)
                runs(vec![Runs::converts([haystack, pattern, replacement])])
                => (format!("string_{op} {haystack}, {pattern}, {replacement}"));
            // Remove a literal string prefix or suffix when it is present.
            StringRemoveAffix {
                // Affix side to remove.
                op: [$crate::StringAffixOp],
                // String value to transform.
                haystack: one,
                // Affix to remove.
                affix: one,
            } runs(vec![Runs::converts([haystack, affix])])
                => (format!("string_{} {haystack}, {affix}", op.remove_text()));
            // Repeat a string a numeric number of times.
            //
            // JavaScript throws a `RangeError` for a negative or infinite count
            // and for a result past its longest string. The op tests for it
            // unless the frontend proved the count is a small constant.
            StringRepeat {
                // String value to repeat.
                operand: one,
                // Number of repetitions.
                count: one,
                // Whether the count can be one JavaScript rejects.
                count_checked: [bool],
            } runs(vec![Runs::converts([operand, count])])
                => (format!("string_repeat {operand}, {count}{}", if *count_checked { " checked" } else { "" }));
            // The string of the numbers `codes`, each one UTF-16 code unit or one code
            // point: `String.fromCharCode(a, b)` / `String.fromCodePoint(a, b)`.
            //
            // Every operand is already a number. A call that spreads a list hands
            // over the list itself, through [`ExprKind::PrimitiveCast`].
            StringFromCodes {
                // What one number stands for.
                kind: [$crate::TextCodeKind],
                // The numbers, in order.
                codes: many,
            } runs(vec![Runs::converts(codes)])
                => (format!("{kind} {}", codes.join(", ")));
            // Pad a string to a target length.
            StringPad {
                // Padding side.
                op: [$crate::StringPadOp],
                // String value to pad.
                operand: one,
                // Target string length.
                target_len: one,
                // Padding string.
                pad: one,
            } runs(vec![Runs::converts([operand, target_len, pad])])
                => (format!("string_{op} {operand}, {target_len}, {pad}"));
            // Test whether every character in a string satisfies a predicate.
            StringPredicate {
                // Predicate to apply.
                op: [$crate::StringPredicateOp],
                // String value to test.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                => (format!("string_{op} {operand}"));
            // `receiver.match(pattern)` / `receiver.search(pattern)` on an
            // erased receiver, resolved by the receiver's run-time value (see
            // [`$crate::ErasedPatternMethod`]). The result is erased: what a
            // dynamically chosen method answers has no static shape.
            ErasedPatternCall {
                // The method called.
                method: [$crate::ErasedPatternMethod],
                // The erased receiver.
                receiver: one @READ,
                // The pattern argument (a `RegExp`, a string, or anything).
                pattern: one @READ,
                // The source spelling of the callee (`item.match`), which a
                // receiver without the member names in its `TypeError`.
                callee: [String],
            } runs(vec![Runs::Anything])
                fallible(true)
                call(format!("@erased_{method}"))
                => (format!("erased_{method} {receiver}, {pattern} ({callee})"));
            // The pattern of `replaceAll` or `matchAll`, as it is, unless it holds
            // a `RegExp` without the `g` flag: that throws a catchable `TypeError`.
            //
            // Only a pattern whose flags the program does not fix needs it.
            GlobalPattern {
                // The method the pattern is given to.
                method: [$crate::GlobalPatternMethod],
                // The pattern: a `RegExp`, or a value that may hold one.
                pattern: one,
            } runs(vec![Runs::converts([pattern])])
                fallible(true)
                call(format!("@global_pattern_{method}"))
                => (format!("global_pattern_{method} {pattern}"));
            // Test whether a regex pattern matches a string.
            RegexIsMatch {
                // Regex pattern text.
                pattern: one,
                // String value being matched.
                haystack: one,
            } runs(vec![Runs::converts([pattern, haystack])])
                => (format!("regex_search {pattern}, {haystack}"));
            // Replace regex matches with a replacement string.
            RegexReplace {
                // Replacement operation to apply.
                op: [$crate::StringReplaceOp],
                // Regex pattern text.
                pattern: one,
                // String value to transform.
                haystack: one,
                // Replacement text.
                replacement: one,
            }
                updates_state(pattern)
                runs(vec![Runs::converts([pattern, haystack, replacement])])
                => (
                    hir: format!("regex_{op} {pattern}, {haystack}, {replacement}"),
                    mir: format!("regex_{} {pattern}, {haystack}, {replacement}", op.mir_regex_text()),
                );
            // Replace regex matches with the result of a callback.
            RegexReplaceCallback {
                // Replacement operation to apply.
                op: [$crate::StringReplaceOp],
                // Regex pattern text.
                pattern: one,
                // String value to transform.
                haystack: one,
                // Callback receiving the matched text and returning replacement text.
                callback: one,
                // The ECMA-262 replacer arguments the callback declared, in order —
                // `(matched, p1, …, pN, position, string)` truncated to its arity.
                // Resolved in the frontend, where the pattern's capture-group count is
                // known, so the emitter only has to render each role.
                args: [Vec<$crate::RegexReplaceArg>],
            }
                updates_state(pattern)
                runs(vec![Runs::converts([pattern, haystack]), Runs::calls([callback])])
                => (
                    hir: format!("regex_{} {pattern}, {haystack}, {callback} [{}]", op.callback_text(), regex_replace_args_text(args)),
                    mir: format!("regex_{} {pattern}, {haystack}, {callback} [{}]", op.mir_callback_text(), regex_replace_args_text(args)),
                );
            // Split a string with a regex pattern.
            RegexSplit {
                // Regex pattern text.
                pattern: one,
                // String value to split.
                haystack: one,
            } runs(vec![Runs::converts([pattern, haystack])])
                fresh(true)
                => (format!("regex_split {pattern}, {haystack}"));
            // Return the first regex match as a JavaScript-like match array.
            RegexFind {
                // Regex pattern text.
                pattern: one,
                // String value to search.
                haystack: one,
            }
                updates_state(pattern)
                runs(vec![Runs::converts([pattern, haystack])])
                => (format!("regex_find {pattern}, {haystack}"));
            // Execute a JavaScript-like `RegExp` value and return a match object.
            RegexExec {
                // `RegExp` value.
                regex: one,
                // String value to search.
                haystack: one,
            }
                updates_state(regex)
                runs(vec![Runs::converts([haystack])])
                => (format!("regex_exec {regex}, {haystack}"));
            // `regex.test(haystack)` on a CONCRETE `RegExp` receiver.
            //
            // Answers a `bool` directly. Distinct from [`Self::RegexIsMatch`], which
            // takes a pattern STRING and is a pure predicate: this one is the stateful
            // spelling, so a `/g` or `/y` receiver reads and advances its `lastIndex`
            // exactly as `exec` does. Distinct from [`Self::RegexExec`] because the
            // answer is the boolean, not the match — building a match object and then
            // erasing it to compare against `null` is what this replaced.
            RegexTest {
                // `RegExp` value.
                regex: one,
                // String value to search.
                haystack: one,
            }
                updates_state(regex)
                runs(vec![Runs::converts([haystack])])
                => (format!("regex_test {regex} {haystack}"));
            // Return every match index from JavaScript `String.prototype.matchAll`.
            RegexMatchAll {
                // `RegExp` value.
                regex: one,
                // String value to search.
                haystack: one,
            } runs(vec![Runs::converts([haystack])])
                => (format!("regex_match_all {regex}, {haystack}"));
            // Read a single character from a string as a string value.
            StringCharAt {
                // String value to index.
                operand: one,
                // Numeric character index.
                index: one,
            } runs(vec![Runs::converts([operand, index])])
                => (format!("string_char_at {operand}, {index}"));
            // Read a single character code from a string as a numeric value.
            StringCharCodeAt {
                // String value to index.
                operand: one,
                // Numeric character index.
                index: one,
            } runs(vec![Runs::converts([operand, index])])
                => (format!("string_char_code_at {operand}, {index}"));
            // Read the code point starting at a string index, or `undefined`
            // past the end (`String.prototype.codePointAt`).
            StringCodePointAt {
                // String value to index.
                operand: one,
                // Numeric index.
                index: one,
            } runs(vec![Runs::converts([operand, index])])
                => (format!("string_code_point_at {operand}, {index}"));
            // Test whether one string contains another string.
            StringContains {
                // String value to search in.
                haystack: one,
                // Substring to search for.
                needle: one,
                // Optional JavaScript `position` argument for `String.prototype.includes`.
                //
                // When present, the search starts at this position (truncated toward
                // zero and clamped to the valid range). `None` means search from the start.
                from_index: opt,
            } runs(vec![Runs::converts([haystack, needle].into_iter().chain(from_index))])
                => (
                    {
                        let base = format!("string_contains {haystack}, {needle}");
                        from_index.map_or_else(|| base.clone(), |index| format!("{base}, {index}"))
                    }
                );
            // Take a substring slice from a string.
            StringSlice {
                // String value to slice.
                operand: one,
                // Inclusive start index, or omitted for zero.
                start: opt,
                // Exclusive end index, or omitted for string length; a
                // length for [`StringSliceKind::Substr`](crate::StringSliceKind).
                end: opt,
                // The bound rule.
                kind: [$crate::StringSliceKind],
            } runs(vec![Runs::converts([operand].into_iter().chain(start).chain(end))])
                => (format!("{} {}, {}, {}", kind.text(), operand, opt(&start), opt(&end)));
            // Test whether a list contains an item.
            ListContains {
                // List value to search in.
                list: one @RECV,
                // Item to search for.
                item: one @READ,
            } runs(vec![Runs::compares([list])])
                moves(Some(Moves::new(&[LIST, T], READ)))
                => (format!("list_contains {list}, {item}"));
            // Test whether a set contains an item.
            SetContains {
                // Set value to search in.
                set: one,
                // Item to search for.
                item: one,
            } runs(vec![Runs::compares([set])])
                moves(Some(Moves::new(&[LIST, T], READ)))
                => (format!("set_contains {set}, {item}"));
            // Test whether two sets have no shared items.
            SetDisjoint {
                // Left set operand.
                left: one,
                // Right set operand.
                right: one,
            } runs(vec![Runs::compares([left])])
                moves(Some(Moves::new(&[LIST, LIST], READ)))
                => (format!("set_isdisjoint {left}, {right}"));
            // Test a relation between two sets.
            SetRelation {
                // Set relation to evaluate.
                op: [$crate::SetRelationOp],
                // Left set operand.
                left: one,
                // Right set operand.
                right: one,
            } runs(vec![Runs::compares([left])])
                moves(Some(Moves::new(&[LIST, LIST], READ)))
                => (format!("set_{op} {left}, {right}"));
            // Insert an item into a set.
            SetAdd {
                // Set value to mutate.
                set: one @RECV,
                // Item to insert.
                item: one @STORED,
            }
                moves(Some(Moves::new(&[LIST, T], LIST)))
                mutates(Some(set))
                runs(vec![Runs::compares([set])])
                => (format!("set_add {set}, {item}"));
            // Remove an item from a set.
            SetRemove {
                // Missing-item behavior.
                op: [$crate::SetRemoveOp],
                // Set value to mutate.
                set: one,
                // Item to remove.
                item: one,
            }
                moves(Some(Moves::new(&[LIST, T], READ)))
                mutates(Some(set))
                runs(vec![Runs::compares([set])])
                fallible(matches!(op, $crate::SetRemoveOp::Remove))
                call("@set_remove".to_owned())
                => (format!("set_{op} {set}, {item}"));
            // Clear all items from a set.
            SetClear {
                // Set value to mutate.
                set: one,
            }
                moves(Some(Moves::new(&[READ], READ)))
                mutates(Some(set))
                => (format!("set_clear {set}"));
            // Replace the members of `set` IN PLACE with `set <op> other`:
            // Python's `s |= t`, `s &= t`, `s -= t`, `s ^= t` and the
            // `update` / `intersection_update` / `difference_update` /
            // `symmetric_difference_update` methods. Every alias of the set
            // sees the new members; the result is `None`.
            SetUpdate {
                // Set algebra the new members come from.
                op: [$crate::SetBinaryOp],
                // Set value to mutate.
                set: one,
                // The other operand.
                other: one,
            }
                moves(Some(Moves::new(&[LIST, LIST], READ)))
                mutates(Some(set))
                runs(vec![Runs::Iterates(vec![other]), Runs::compares([set])])
                => (format!("set_{op}_update {set}, {other}"));
            // Return a shallow copy of a set.
            SetCopy {
                // Set value to copy.
                set: one,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST], LIST)))
                => (format!("set_copy {set}"));
            // Combine two sets into a new set.
            SetBinary {
                // Set operation to apply.
                op: [$crate::SetBinaryOp],
                // Left set operand.
                left: one,
                // Right set operand.
                right: one,
            } runs(vec![Runs::compares([left])])
                moves(Some(Moves::new(&[LIST, LIST], LIST)))
                => (format!("set_{op} {left}, {right}"));
            // Project values or entries from a set.
            SetProjection {
                // Projection to apply.
                op: [$crate::SetProjectionOp],
                // Set value to project.
                set: one,
            } changes(nothing)
                moves(Some(match op {
                    $crate::SetProjectionOp::Values => Moves::new(&[LIST], LIST),
                    $crate::SetProjectionOp::Entries => Moves::new(&[LIST], Moved::Of(&[Moved::Of(&[T, T])])),
                }))
                fresh(true)
                => (format!("set_{op} {set}"));
            // `new Headers(init?)`.
            //
            // `init` is a record, a list of name/value pairs, or another `Headers`
            // value; which one is decided from the initializer's static type, so the
            // construction stays a concrete typed value with no runtime tag test.
            HeadersNew {
                // Optional initializer expression.
                init: opt,
            } runs(vec![Runs::own_getters(init), Runs::converts(init)])
                => (
                    init.map_or_else(
                        || "headers_new".to_owned(),
                        |init| format!("headers_new {init}"),
                    )
                );
            // `new URLSearchParams(init?)`.
            //
            // `init` is a query string, a record, a list of name/value pairs, or
            // another `URLSearchParams`; the initializer's static type selects the
            // conversion.
            UrlSearchParamsNew {
                // Optional initializer expression.
                init: opt,
            } runs(vec![Runs::own_getters(init), Runs::converts(init)])
                => (
                    init.map_or_else(
                        || "url_search_params_new".to_owned(),
                        |init| format!("url_search_params_new {init}"),
                    )
                );
            // `new TextEncoder()`.
            //
            // No initializer: the spec gives the constructor no arguments and fixes
            // the encoding at UTF-8.
            TextEncoderNew changes(nothing)
                => ("text_encoder_new".to_owned());
            // `new TextDecoder(label?)`.
            //
            // `label` is the encoding label. Only the UTF-8 labels are modeled; any
            // other label is a named blocker at lowering rather than a decoder that
            // silently decodes as UTF-8.
            TextDecoderNew {
                // The optional encoding-label expression.
                label: opt,
            } runs(vec![Runs::converts(label)])
                => (
                    label.map_or_else(
                        || "text_decoder_new".to_owned(),
                        |label| format!("text_decoder_new {label}"),
                    )
                );
            // Apply a `TextEncoder` member to a concrete receiver.
            TextEncoderOp {
                // Which member this reads or calls.
                op: [$crate::TextEncoderOp],
                // The `TextEncoder` receiver.
                encoder: one,
                // Operation arguments (the string to encode, or none).
                args: many,
            } runs(vec![Runs::converts(args)])
                => (format!("text_encoder_{op} {}{}", encoder, tail(" ", ", ", &args)));
            // Apply a `TextDecoder` member to a concrete receiver.
            TextDecoderOp {
                // Which member this reads or calls.
                op: [$crate::TextDecoderOp],
                // The `TextDecoder` receiver.
                decoder: one,
                // Operation arguments (the byte view to decode, or none).
                args: many,
            } runs(vec![Runs::converts(args)])
                => (format!("text_decoder_{op} {}{}", decoder, tail(" ", ", ", &args)));
            // The ambient global object (`globalThis`, `global`), as ONE shared value.
            //
            // **Dynamic boundary.** JavaScript's global object is an open property bag
            // the program and its host both write to (`Object.assign(globalThis, {..})`,
            // `globalThis.x = v`, a host-injected `declare const X`), so its members
            // have no static shape a struct, union or generic could describe — which
            // names exist is decided by whatever ran before the read. Every reference
            // therefore evaluates to the same erased object (a thread-local
            // `SmeltObject` carrying the `__smelt_global_object` marker), and a typed
            // read of a member goes through a checked cast at the read site.
            GlobalObject changes(nothing)
                => ("global_object".to_owned());
            // Construct a value of the concrete typed-array family.
            //
            // One node for all twelve source constructors — the eleven views and
            // `ArrayBuffer` — because the element kind is a runtime property selected
            // by the name, not a different operation. Codegen reads the name to pick
            // the kind (or the storage half) and the ARGUMENT TYPES to pick the
            // spelling: a number is a length, a list is elements, a buffer is a
            // re-view over shared storage, another view is an element-by-element
            // conversion, and an erased value is the one honest dynamic boundary.
            //
            // A view over an existing buffer is validated by JavaScript: an
            // offset that is not a multiple of the element size, a buffer
            // whose length is not one (with no length given), or a window
            // past the buffer's end throws `RangeError`. Such a construction
            // is `checked`, and fallible.
            TypedArrayNew {
                // The source constructor name — one of the eleven views, or
                // `ArrayBuffer`.
                class_name: [String],
                // The constructor arguments, as written.
                args: many,
                // Whether this re-views a buffer in a way JavaScript can
                // reject: a view with an offset or length argument, or with a
                // lone `ArrayBuffer` argument at an element size above one
                // byte (a one-byte view of a whole buffer always fits).
                checked: [bool],
            } runs(vec![Runs::Iterates(args.iter().collect()), Runs::converts(args)])
                fallible(*checked)
                call("@typed_array_view".to_owned())
                => (format!(
                    "typed_array_new {class_name}{}{}",
                    tail(" ", " ", &args),
                    if *checked { " (checked)" } else { "" }
                ));
            // Read a member of, or call a method on, the concrete typed-array family.
            ByteArrayOp {
                // Which member this reads or calls.
                op: [$crate::ByteArrayOp],
                // The view (or byte-storage) receiver.
                bytes: one,
                // Operation arguments (a range, a value, a source view, or none).
                args: many,
            } stores(matches!(op, $crate::ByteArrayOp::Set | $crate::ByteArrayOp::Fill))
                runs(vec![Runs::converts(args)])
                => (format!("byte_array_{} {bytes}{}", op.name(), tail(" ", " ", &args)));
            // Apply a `URLSearchParams` operation to a concrete receiver.
            UrlSearchParamsOp {
                // Which operation this call performs.
                op: [$crate::UrlSearchParamsOp],
                // The `URLSearchParams` receiver.
                params: one,
                // Operation arguments (name, or name and value).
                args: many,
            }
                updates_state(params)
                stores(matches!(op, $crate::UrlSearchParamsOp::Set | $crate::UrlSearchParamsOp::Append | $crate::UrlSearchParamsOp::Delete | $crate::UrlSearchParamsOp::Sort))
                runs(vec![Runs::converts(args)])
                => (format!("url_search_params_{op} {}{}", params, tail(", ", ", ", &args)));
            // An operation of `AbortController` or `AbortSignal`; see [`AbortOp`].
            AbortOp {
                // Which operation it is.
                op: [$crate::AbortOp],
                // The instance a method is called on, then its arguments: a signal
                // keeps its listeners, its reason and the signals it follows.
                args: many @STORED,
            } runs(if matches!(op, $crate::AbortOp::Fire | $crate::AbortOp::Dispatch) { vec![Runs::Anything] } else { Vec::new() })
                fallible(matches!(op, $crate::AbortOp::Check))
                call(format!("@abort_{op}"))
                => (format!("abort_{op}{}", tail(" ", ", ", &args)));
            // Apply a `WebCrypto` operation.
            //
            // No receiver operand: the `crypto` namespace holds no state a program can
            // observe, so the call is its arguments (see `smelt_hir::CryptoOp`).
            CryptoOp {
                // Which operation this call performs.
                op: [$crate::CryptoOp],
                // Operation arguments, in source order.
                args: many,
            } stores(matches!(op, $crate::CryptoOp::GetRandomValues))
                runs(vec![Runs::converts(args)])
                => (format!("crypto_{op}{}", tail(" ", ", ", &args)));
            // `new Error(message, { cause })` and the other error classes of the
            // language: a value of the type `Error` with the own properties it was
            // given (`cause`, the `errors` of an `AggregateError`).
            ErrorNew {
                // The class it is of (`"TypeError"`).
                class_name: [String],
                // The message, a text.
                message: one,
                // The name of each further property, in the order of `values`.
                names: [Vec<String>],
                // Their values.
                values: many,
                // The options, where the program does not write them in place: what
                // they hold is known when it runs.
                options: opt,
            } runs(vec![Runs::converts([message]), Runs::own_getters(options)])
                => (names.iter().map(String::as_str).zip(&values).chain(options.iter().map(|given| ("options", given))).fold(
                    format!("error_new {class_name} {message}"),
                    |text, (name, value)| format!("{text}, {name}: {value}"),
                ));
            // `new FormData()`.
            //
            // No initializer: the spec's constructor takes an optional `HTMLFormElement`
            // only, which is DOM and outside the profile, so a form is always built
            // empty and filled with `append`.
            FormDataNew changes(nothing)
                => ("form_data_new".to_owned());
            // Apply a `FormData` operation to a concrete receiver.
            FormDataOp {
                // Which operation this call performs.
                op: [$crate::FormDataOp],
                // The `FormData` receiver.
                form: one,
                // Operation arguments (name; name and value; or a callback).
                args: many,
            } stores(matches!(op, $crate::FormDataOp::Set | $crate::FormDataOp::Append | $crate::FormDataOp::Delete))
                runs(vec![Runs::converts(args)])
                fresh(true)
                => (format!("form_data_{op} {}{}", form, tail(", ", ", ", &args)));
            // `new Response(body?, init?)`.
            //
            // The init object's keys are lowered to their own fields rather than kept
            // as a record: `status`, `statusText` and `headers` have exact source types
            // (`number`, `string`, `HeadersInit`), and keeping them typed here is what
            // lets codegen build the concrete `SmeltResponse` without re-deriving a
            // shape from an erased record at run time. An init that is not an object
            // literal cannot be split this way and is a named blocker in the frontend.
            ResponseNew {
                // The body argument, when the source passed one.
                body: opt,
                // `init.status`, when the init literal set it.
                status: opt,
                // `init.statusText`, when the init literal set it.
                status_text: opt,
                // `init.headers`, when the init literal set it.
                headers: opt,
            } runs(vec![Runs::own_getters(body.iter().chain(headers)), Runs::converts(body.iter().chain(status).chain(status_text).chain(headers))])
                => (
                    {
                        let mut parts = Vec::new();
                        if let Some(body) = body {
                            parts.push(format!("body={body}"));
                        }
                        if let Some(status) = status {
                            parts.push(format!("status={status}"));
                        }
                        if let Some(status_text) = status_text {
                            parts.push(format!("status_text={status_text}"));
                        }
                        if let Some(headers) = headers {
                            parts.push(format!("headers={headers}"));
                        }
                        if parts.is_empty() {
                            "response_new".to_owned()
                        } else {
                            format!("response_new {}", parts.join(" "))
                        }
                    }
                );
            // `new EventEmitter()`.
            //
            // No options are modeled: the constructor's only argument is
            // `{ captureRejections }`, which changes how a rejected promise returned
            // by a listener is reported and has no meaning until listeners can be
            // async here.
            EventEmitterNew changes(nothing)
                => ("event_emitter_new".to_owned());
            // `process.env.NAME`: the variable from the process environment, or
            // `undefined` when it is not set. Typed `Optional<String>`.
            ProcessEnvRead {
                // The variable's name.
                name: [String],
            } hidden(globals)
                => (format!("process_env_read {name:?}"));
            // `process.env` read as a value: one dictionary for the whole run, which
            // `ProcessEnvRead` reads too in a program that has it. Typed
            // `Dict<String, Optional<String>>`.
            ProcessEnv hidden(globals)
                => ("process_env".to_owned());
            // `process.argv`: the executable path twice (it is both the
            // runtime Node would name first and the script it would name
            // second), then the arguments the program was started with, so
            // `process.argv.slice(2)` is the user's arguments as under Node.
            // Typed `List<String>`.
            ProcessArgv changes(nothing)
                fresh(true)
                => ("process_argv".to_owned());
            // The global `console` read as a value (`.catch(console.error)`),
            // one erased object for the whole run. A call written
            // `console.log(..)` is the console builtin instead.
            ConsoleValue changes(nothing)
                => ("console_value".to_owned());
            // `process.stdout` or `process.stderr` read as a value, one erased
            // object each for the whole run.
            ProcessStream {
                // Whether it is standard error.
                stderr: [bool],
            } changes(nothing)
                => (format!("process_stream stderr {stderr}"));
            // `process.stdout.write(text)` of a string: write it as it is, at
            // once, and answer `true`.
            StreamWrite {
                // The text to write.
                text: one @READ,
                // Whether it goes to standard error.
                stderr: [bool],
            } runs(vec![Runs::converts([text])])
                => (format!("stream_write {text}, stderr {stderr}"));
            // An `EventEmitter` member operation on a concrete emitter receiver.
            //
            // The receiver is any value whose class
            // [`has_event_emitter`](smelt_stdlib::StdlibClass::has_event_emitter) — an
            // `EventEmitter` itself, or a `node:http` `IncomingMessage`, which holds
            // one by composition.
            EventEmitterOp {
                // Which operation this member performs.
                op: [$crate::EventEmitterOp],
                // The emitter receiver.
                emitter: one,
                // The event name, followed by the operation's own arguments.
                args: many,
            } runs(vec![Runs::Anything])
                => (format!("emitter_{op} {}{}", emitter, tail(" ", " ", &args)));
            // `createServer(handler)` from `node:http`.
            //
            // The handler is stored CONCRETELY: unlike an event listener, its
            // signature is fixed by the module — `(IncomingMessage, ServerResponse)` —
            // so it needs none of the erasure the emitter's listener list needs.
            HttpCreateServer {
                // The request handler, called once per accepted request.
                handler: one,
            } changes(nothing)
                => (format!("http_create_server {handler}"));
            // `new DatabaseSync(path)` (`smelt_hir::ExprKind::SqliteOpen`).
            SqliteOpen {
                // The database file, or `":memory:"`.
                path: one,
            } runs(vec![Runs::converts([path])])
                => (format!("sqlite_open {path}"));
            // A `node:sqlite` operation (`smelt_hir::ExprKind::SqliteOp`).
            SqliteOp {
                // Which operation.
                op: [$crate::SqliteOp],
                // The `DatabaseSync` or `StatementSync` receiver.
                receiver: one,
                // The SQL text for `exec`/`prepare`; the bound parameters, erased,
                // for `all`/`get`/`run`.
                args: many,
            } stores(true)
                runs(vec![Runs::calls(args), Runs::converts(args)])
                => (
                    {
                        let mut text = format!("sqlite_{op:?} {receiver}").to_lowercase();
                        for arg in args {
                            text.push(' ');
                            text.push_str(&arg);
                        }
                        text
                    }
                );
            // A `node:http` server answering requests with a fetch handler.
            //
            // What `@hono/node-server`'s `serve` builds: every request is converted to
            // a fetch `Request`, passed to `fetch`, and the `Response` it answers
            // (directly or through a promise) is written back. `fetch` keeps the
            // program's own function type; it is called with the request alone, so
            // its further parameters are optional.
            HttpCreateFetchServer {
                // The fetch handler, called once per accepted request.
                fetch: one,
            } changes(nothing)
                => (format!("http_create_fetch_server {fetch}"));
            // A `node:http` `Server` member operation.
            HttpServerOp {
                // Which operation this member performs.
                op: [$crate::HttpServerOp],
                // The server receiver.
                server: one,
                // The operation's arguments: `listen` takes a port, an optional host,
                // and an optional listening callback; the others take none.
                args: many,
            } runs(vec![Runs::Anything])
                => (format!("http_server_{op} {}{}", server, tail(" ", " ", &args)));
            // A `node:http` `IncomingMessage` property read.
            IncomingMessageOp {
                // Which property this reads.
                op: [$crate::IncomingMessageOp],
                // The request receiver.
                message: one,
            } changes(nothing)
                => (format!("incoming_message_{op} {message}"));
            // A `node:http` `ServerResponse` member operation.
            ServerResponseOp {
                // Which operation this member performs.
                op: [$crate::ServerResponseOp],
                // The response receiver.
                response: one,
                // The operation's arguments, in source order.
                args: many,
            } stores(true)
                runs(vec![Runs::calls(args), Runs::converts(args)])
                => (format!("server_response_{op} {}{}", response, tail(" ", " ", &args)));
            // `new Request(input, init?)`.
            //
            // `input` is the request URL; `method`, `headers` and `body` come from the
            // init literal's keys, split into typed fields for the same reason
            // [`Self::ResponseNew`] splits its own.
            RequestNew {
                // The URL argument.
                input: one,
                // `init.method`, when the init literal set it.
                method: opt,
                // `init.headers`, when the init literal set it.
                headers: opt,
                // `init.body`, when the init literal set it.
                body: opt,
                // `init.signal`, when the init literal set it.
                //
                // The request's own signal is not this value: the spec makes it a
                // DEPENDENT signal that follows this one, so `request.signal` is a
                // distinct object that aborts when this one does. See
                // `abort-signal-reason-and-statics.md` (in git history).
                signal: opt,
                // The STORED `RequestInit` members the init supplied, in source order.
                //
                // A list rather than eight more `Option` fields because these keys
                // differ in nothing the constructor does with them: each is a scalar
                // that overrides one stored slot. `method`/`headers`/`body` stay their
                // own fields because they feed the transport identity instead, and
                // `signal` because it registers a follow rather than storing a value.
                init_members: {$crate::RequestInitMember},
            } runs(vec![Runs::own_getters([input].into_iter().chain(headers)), Runs::converts([input].into_iter().chain(method).chain(headers).chain(body))])
                => (
                    {
                        let mut parts = vec![format!("input={input}")];
                        if let Some(method) = method {
                            parts.push(format!("method={method}"));
                        }
                        if let Some(headers) = headers {
                            parts.push(format!("headers={headers}"));
                        }
                        if let Some(body) = body {
                            parts.push(format!("body={body}"));
                        }
                        if let Some(signal) = signal {
                            parts.push(format!("signal={signal}"));
                        }
                        for (member, value) in init_members {
                            parts.push(format!("{}={}", member.field_name(), value));
                        }
                        format!("request_new {}", parts.join(" "))
                    }
                );
            // A `Request` member operation on a concrete `Request` receiver.
            RequestOp {
                // Which operation this member performs.
                op: [$crate::RequestOp],
                // The `Request` receiver.
                request: one,
                // Operation arguments; every modeled member is nullary today.
                args: many,
            } stores(matches!(op, $crate::RequestOp::Body | $crate::RequestOp::Text | $crate::RequestOp::Json | $crate::RequestOp::FormData | $crate::RequestOp::ArrayBuffer | $crate::RequestOp::Bytes))
                => (format!("request_{op} {}{}", request, tail(" ", " ", &args)));
            // A `Response` member operation on a concrete `Response` receiver.
            ResponseOp {
                // Which operation this member performs.
                op: [$crate::ResponseOp],
                // The `Response` receiver.
                response: one,
                // Operation arguments; every modeled member is nullary today.
                args: many,
            } stores(matches!(op, $crate::ResponseOp::Body | $crate::ResponseOp::Text | $crate::ResponseOp::Json | $crate::ResponseOp::FormData | $crate::ResponseOp::ArrayBuffer | $crate::ResponseOp::Bytes))
                => (format!("response_{op} {}{}", response, tail(" ", " ", &args)));
            // Apply a WHATWG `Headers` operation to a concrete `Headers` receiver.
            HeadersOp {
                // Which header operation this call performs.
                op: [$crate::HeadersOp],
                // The `Headers` receiver.
                headers: one,
                // Operation arguments (name, or name and value).
                args: many,
            } stores(matches!(op, $crate::HeadersOp::Set | $crate::HeadersOp::Append | $crate::HeadersOp::Delete))
                runs(vec![Runs::converts(args)])
                => (format!("headers_{op} {}{}", headers, tail(", ", ", ", &args)));
            // Concatenate two lists into a new list.
            ListConcat {
                // Left list value.
                left: one @RECV,
                // Right list value.
                right: one @RECV,
            } runs(vec![Runs::Iterates(vec![left, right])])
                moves(Some(Moves::new(&[LIST, LIST], LIST)))
                fresh(true)
                => (format!("list_concat {left}, {right}"));
            // Python's `list * n` (and `n * list`): a NEW list holding the
            // list's elements `n` times over, the elements themselves shared
            // (a shallow copy, as `CPython` makes). A count of zero or less is
            // the empty list.
            ListRepeat {
                // The repeated list.
                list: one @RECV,
                // The repeat count, a machine integer.
                count: one,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST, READ], LIST)))
                fresh(true)
                => (format!("list_repeat {list}, {count}"));
            // Normalize one `Array.prototype.concat` argument whose static type is
            // erased into the list of items it contributes.
            //
            // JavaScript splices an array argument's elements into the result and
            // appends any other value as a single element. A concretely-typed argument
            // settles that at lowering time; an `unknown`, type-parameter, or mixed
            // union argument can be either shape at runtime, so the choice is deferred.
            // The node's type is the receiver's list type.
            ConcatSpread {
                // The erased argument value.
                value: one,
            } runs(vec![Runs::own_getters([value])])
                => (format!("concat_spread {value}"));
            // Find an item index in a list, returning -1 when absent.
            ListSearch {
                // Search direction.
                op: [$crate::ListSearchOp],
                // List value to search.
                list: one @RECV,
                // Item to search for.
                item: one @READ,
                // Optional JavaScript `fromIndex` argument for `Array.prototype.indexOf`
                // and `lastIndexOf`.
                //
                // When present, the search starts at this index (truncated toward zero;
                // negative values count back from the end). `None` searches the whole array.
                from_index: opt @READ,
            } runs(vec![Runs::compares([list])])
                moves(Some(Moves::new(&[LIST, T, READ], READ)))
                => (
                    {
                        let base = format!("list_{op} {list}, {item}");
                        from_index.map_or_else(|| base.clone(), |index| format!("{base}, {index}"))
                    }
                );
            // Apply a capture-free callback to a list operation.
            ListCallback {
                // List callback operation to apply.
                op: [$crate::ListCallbackOp],
                // Which elements are visited when the callback changes the list.
                walk: [$crate::ListWalk],
                // List value to process.
                list: one @CALLED,
                // Closure or callable value.
                callback: one @CALLED,
            } runs(vec![Runs::calls([list, callback])])
                moves(Some(match op {
                    $crate::ListCallbackOp::Map => {
                        Moves::new(&[LIST, Moved::Function(&[T, READ, LIST], &U)], OTHER_LIST)
                    }
                    $crate::ListCallbackOp::FlatMap => {
                        Moves::new(&[LIST, Moved::Function(&[T, READ, LIST], &OTHER_LIST)], OTHER_LIST)
                    }
                    $crate::ListCallbackOp::Filter => Moves::new(&[LIST, TEST], LIST),
                    $crate::ListCallbackOp::Find | $crate::ListCallbackOp::FindLast => {
                        Moves::new(&[LIST, TEST], T)
                    }
                    $crate::ListCallbackOp::FindIndex
                    | $crate::ListCallbackOp::FindLastIndex
                    | $crate::ListCallbackOp::Some
                    | $crate::ListCallbackOp::Every
                    | $crate::ListCallbackOp::ForEach => Moves::new(&[LIST, TEST], READ),
                }))
                // JavaScript hands the receiver to the callback as its third argument, so
                // the callback can retain a handle on the array: the receiver escapes.
                fresh(matches!(
                    op,
                    $crate::ListCallbackOp::Map
                        | $crate::ListCallbackOp::Filter
                        | $crate::ListCallbackOp::FlatMap
                ))
                => (format!("list_{op} {list}, {callback}{}", if matches!(walk, $crate::ListWalk::Iterator) { " iterator" } else { "" }));
            // Build a sparse-like unknown list from a numeric length.
            ListFromLength {
                // Numeric length source.
                length: one @READ,
                // Whether `length` can be one no array has, which `new Array`
                // throws a `RangeError` for (`Array.from` rounds it instead).
                length_checked: [bool],
            } changes(nothing)
                fresh(true)
                => (format!("list_from_length {length}{}", if *length_checked { " checked" } else { "" }));
            // An EMPTY list with room reserved for `capacity` elements. No
            // frontend produces it: MIR's `ListAscendingFill` rewrites a
            // [`ListFromLength`](Self::ListFromLength) into it once it proves
            // every slot is written, in ascending order, before any read, so
            // the holes the allocation would materialise are never observed.
            ListWithCapacity {
                // Numeric capacity; floored and clamped at zero like a length.
                capacity: one @READ,
                // [`ListFromLength`](Self::ListFromLength)'s `length_checked`.
                capacity_checked: [bool],
            } changes(nothing)
                fresh(true)
                => (format!("list_with_capacity {capacity}{}", if *capacity_checked { " checked" } else { "" }));
            // The length of `new Array(length)`: `length` itself, or the
            // `RangeError` for one that no array has. No frontend produces it:
            // MIR's `IntegerRange` splits it from a checked allocation, for the
            // loops that count up to it.
            ArrayLength {
                // Numeric length source.
                length: one @READ,
            } runs(vec![Runs::converts([length])])
                => (format!("array_length {length}"));
            // Build a list by invoking a mapper for indexes from zero to length.
            ListFromLengthMap {
                // Numeric length source.
                length: one @READ,
                // Closure or callable value.
                callback: one @CALLED,
            } runs(vec![Runs::calls([callback])])
                fresh(true)
                => (format!("list_from_length_map {length}, {callback}"));
            // `Array.prototype.reduce` / `reduceRight`: fold `list` through `callback`.
            ListReduce {
                // List value to reduce.
                list: one @CALLED,
                // Initial accumulator value, or omitted for JavaScript-style first-item seeding.
                initial: opt @CALLED,
                // Closure or callable value.
                callback: one @CALLED,
                // `true` for `reduceRight`: visit elements from the last index down to
                // zero (the callback still receives each element's original index).
                from_right: [bool],
            } runs(vec![Runs::calls([list, callback].into_iter().chain(initial))])
                moves(Some(if initial.is_some() {
                    Moves::new(&[LIST, U, Moved::Function(&[U, T, READ, LIST], &U)], U)
                } else {
                    Moves::new(&[LIST, T, Moved::Function(&[T, T, READ, LIST], &T)], T)
                }))
                // The seed flows into the result and through the callback, and `reduce`
                // passes the array as the reducer's fourth argument.
                => (
                    format!(
                        "{} {}, {}, {}",
                        if *from_right {
                            "list_reduce_right"
                        } else {
                            "list_reduce"
                        },
                        list,
                        opt(&initial),
                        callback
                    )
                );
            // Take a shallow slice from a list.
            ListSlice {
                // List value to slice.
                list: one @RECV,
                // Inclusive start index, or omitted for zero.
                start: opt @READ,
                // Exclusive end index, or omitted for collection length.
                end: opt @READ,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST, READ, READ], LIST)))
                fresh(true)
                => (format!("list_slice {}, {}, {}", list, opt(&start), opt(&end)));
            // Remove and optionally insert list items.
            ListSplice {
                // List value to mutate or copy.
                list: one @(if *mutate { RECV_MUT } else { RECV }),
                // Start index.
                start: one @READ,
                // Number of items to delete, or omitted to delete through the end.
                delete_count: opt @READ,
                // Replacement items.
                items: splice @STORED,
                // Whether to mutate the source list and return removed items.
                mutate: [bool],
            }
                moves(Some(Moves::new(&[LIST, READ, READ, T], LIST)))
                mutates(if *mutate { Some(list) } else { None })
                fresh(true)
                => (
                    format!(
                        "list_splice {list}, {start}, {}, [{}], {mutate}",
                        opt(&delete_count),
                        items.join(", ")
                    )
                );
            // Set a list's length (`xs.length = n`): a smaller one drops the
            // elements from it onward, a larger one fills the new slots with
            // the element type's default, as a store past the end does.
            ListResize {
                // List value to mutate.
                list: one @RECV_MUT,
                // The number of elements it is to have.
                length: one @READ,
                // Whether `length` can be one no array has, which throws a
                // `RangeError`.
                length_checked: [bool],
            }
                moves(Some(Moves::new(&[READ, READ], READ)))
                mutates(Some(list))
                => (format!("list_resize {list}, {length}{}", if *length_checked { " checked" } else { "" }));
            // Empty one slot of a list (`delete xs[i]`): the slot holds what a
            // store past the end leaves in a gap, the length stays, and an
            // index the list does not have changes nothing. Answers `true`.
            ListVacate {
                // List value to mutate.
                list: one @RECV_MUT,
                // The number of the slot.
                index: one @READ,
            }
                moves(Some(Moves::new(&[READ, READ], READ)))
                mutates(Some(list))
                => (format!("list_vacate {list}, {index}"));
            // Return a copied list with one replaced item.
            ListWith {
                // List value to copy.
                list: one @RECV,
                // Index to replace.
                index: one @READ,
                // Replacement value.
                value: one @STORED,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST, READ, T], LIST)))
                // `with` copies, but the replacement lands inside the copy.
                fresh(true)
                => (format!("list_with {list}, {index}, {value}"));
            // Flatten a list to an optional JavaScript depth.
            ListFlat {
                // List value to flatten.
                list: one @RECV,
                // Explicit flatten depth, or omitted for JavaScript's depth of one.
                depth: opt @READ,
            } changes(nothing)
                moves(depth.is_none().then_some(Moves::new(&[Moved::Of(&[LIST])], LIST)))
                fresh(true)
                => (format!("list_flat {}, {}", list, opt(&depth)));
            // Project array keys, values, or entries.
            ListProjection {
                // Projection operation.
                op: [$crate::ListProjectionOp],
                // List value to project.
                list: one @RECV,
            } changes(nothing)
                moves(Some(match op {
                    $crate::ListProjectionOp::Keys => Moves::new(&[READ], READ),
                    $crate::ListProjectionOp::Values => Moves::new(&[LIST], LIST),
                    $crate::ListProjectionOp::Entries => Moves::new(&[LIST], NUMBERED),
                }))
                fresh(true)
                => (format!("list_{op} {list}"));
            // Return a shallow copy of a list.
            ListCopy {
                // List value to copy.
                list: one @RECV,
            } runs(vec![Runs::Iterates(vec![list])])
                moves(Some(Moves::new(&[LIST], LIST)))
                fresh(true)
                => (format!("list_copy {list}"));
            // Count list items equal to a target item.
            ListCount {
                // List value to scan.
                list: one @RECV,
                // Item to count.
                item: one @READ,
            } runs(vec![Runs::compares([list])])
                moves(Some(Moves::new(&[LIST, T], READ)))
                => (format!("list_count {list}, {item}"));
            // Sum numeric items in a list.
            ListSum {
                // List value to reduce.
                list: one @RECV,
            } changes(nothing)
                => (format!("list_sum {list}"));
            // Fold boolean items in a list with `all` or `any` semantics.
            ListBoolFold {
                // Fold operation to apply.
                op: [$crate::BoolFoldOp],
                // Boolean list value to reduce.
                list: one @RECV,
            } runs(vec![Runs::Converts(Conversion::Truth, vec![list])])
                => (format!("list_{op} {list}"));
            // Return a sorted copy of a list.
            ListSorted {
                // List value to copy and sort.
                list: one @RECV,
                // Optional key closure for Python `sorted(values, key=...)`.
                //
                // Like other callbacks, the key is a normal closure body referenced by
                // `ExprId`; it maps one list item to a sortable value.
                key: opt @CALLED,
                // Whether to sort in descending order, as in Python `reverse=True`.
                reverse: [bool],
            } runs(vec![Runs::calls(key), Runs::compares([list]), Runs::converts(key.is_none().then_some(list))])
                moves(Some(Moves::new(&[LIST, KEY], LIST)))
                fresh(true)
                => (
                    {
                        let key_text = if key.is_some() { " <key>" } else { "" };
                        let reverse_text = if *reverse { " reverse" } else { "" };
                        format!("list_sorted {list}{key_text}{reverse_text}")
                    }
                );
            // Return a reversed copy of a list.
            ListReversed {
                // List value to copy in reverse order.
                list: one @RECV,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST], LIST)))
                fresh(true)
                => (format!("list_reversed {list}"));
            // Pair list items with zero-based integer indexes.
            ListEnumerate {
                // List value to enumerate.
                list: one @RECV,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST], NUMBERED)))
                fresh(true)
                => (format!("list_enumerate {list}"));
            // Pair two lists elementwise, truncating to the shorter list.
            ListZip {
                // Left list value to zip.
                left: one @RECV,
                // Right list value to zip.
                right: one @RECV,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST, OTHER_LIST], ENTRIES)))
                fresh(true)
                => (format!("list_zip {left}, {right}"));
            // Materialize an integer range as a list.
            ListRange {
                // Inclusive start value.
                start: one @READ,
                // Exclusive end value.
                end: one @READ,
                // Step value.
                step: one @READ,
            } changes(nothing)
                fresh(true)
                => (format!("list_range {start}, {end}, {step}"));
            // Pick one item from a list with a pseudo-random index.
            ListRandomChoice {
                // List value to choose from.
                list: one @RECV,
            } hidden(random)
                moves(Some(Moves::new(&[LIST], T)))
                => (format!("list_random_choice {list}"));
            // Return the first index of an equal list item.
            ListIndex {
                // List value to scan.
                list: one @RECV,
                // Item to locate.
                item: one @READ,
            } runs(vec![Runs::compares([list])])
                moves(Some(Moves::new(&[LIST, T], READ)))
                fallible(true)
                call("@list_index".to_owned())
                => (format!("list_index {list}, {item}"));
            // Test whether a tuple contains an item.
            TupleContains {
                // Tuple value to search in.
                tuple: one,
                // Item to search for.
                item: one,
            } runs(vec![Runs::compares([tuple])])
                moves(Some(Moves::new(&[Moved::Each(&T), T], READ)))
                => (format!("tuple_contains {tuple}, {item}"));
            // Test whether a dictionary contains a key.
            DictContainsKey {
                // Dictionary value to search in.
                dict: one,
                // Key to search for.
                key: one,
                // How far the presence test may look: own properties only
                // (`Object.hasOwn`, a typed collection probe) or the whole prototype
                // chain (the `in` operator).
                lookup: [$crate::PropertyLookup],
            } runs(vec![Runs::Names(dict, key), Runs::compares([key])])
                moves(Some(Moves::new(&[SEEN_MAP, T], READ)))
                => (format!("dict_contains_key {dict}, {key}, {lookup}"));
            // Insert or replace a dictionary key-value pair.
            DictSet {
                // Dictionary value to mutate.
                dict: one @RECV,
                // Key to write.
                key: one @STORED,
                // Value to write.
                value: one @STORED,
            }
                moves(Some(Moves::new(&[MAP, T, U], MAP)))
                mutates(Some(dict)) property(key)
                runs(vec![Runs::Names(dict, key), Runs::compares([key])])
                => (format!("dict_set {dict}, {key}, {value}"));
            // Remove a dictionary key and return whether it existed.
            DictRemoveKey {
                // Dictionary value to mutate.
                dict: one,
                // Key to remove.
                key: one,
            }
                moves(Some(Moves::new(&[MAP, T], READ)))
                mutates(Some(dict)) property(key)
                runs(vec![Runs::Names(dict, key), Runs::compares([key])])
                => (format!("dict_remove_key {dict}, {key}"));
            // Look up a dictionary key and return an optional value or default.
            DictGet {
                // Dictionary value to read.
                dict: one,
                // Key to look up.
                key: one,
                // Optional default value for missing keys.
                default: opt,
            } runs(vec![Runs::Names(dict, key), Runs::compares([key])])
                moves(Some(Moves::new(&[MAP, T, U], U)))
                => (format!("dict_get {}, {}, {}", dict, key, opt(&default)));
            // Return an existing dictionary value or insert and return a default.
            DictSetDefault {
                // Dictionary value to mutate.
                dict: one,
                // Key to look up or insert.
                key: one,
                // Default value to insert for a missing key.
                default: one,
            }
                moves(Some(Moves::new(&[MAP, T, U], U)))
                mutates(Some(dict)) property(key)
                runs(vec![Runs::compares([key])])
                => (format!("dict_setdefault {dict}, {key}, {default}"));
            // Clear all entries from a dictionary and return `None`.
            DictClear {
                // Dictionary value to mutate.
                dict: one,
            }
                moves(Some(Moves::new(&[MAP], READ)))
                mutates(Some(dict))
                => (format!("dict_clear {dict}"));
            // Remove a dictionary key and return its value.
            DictPop {
                // Dictionary value to mutate.
                dict: one,
                // Key to remove.
                key: one,
                // Optional default value for missing keys.
                default: opt,
            }
                moves(Some(Moves::new(&[MAP, T, U], U)))
                mutates(Some(dict))
                runs(vec![Runs::compares([key])])
                fallible(default.is_none())
                call("@dict_pop".to_owned())
                => (format!("dict_pop {}, {}, {}", dict, key, opt(&default)));
            // Python `dict.popitem()`: remove and return the last-inserted
            // `(key, value)` pair, raising `KeyError` on an empty dict.
            DictPopItem {
                // Dictionary value to mutate.
                dict: one,
            }
                moves(Some(Moves::new(&[MAP], MAP)))
                mutates(Some(dict))
                fallible(true)
                call("@dict_popitem".to_owned())
                => (format!("dict_popitem {dict}"));
            // Whether a Python memoized function's store holds a result for
            // `key` (the call's argument values). Reads only: an LRU store's
            // recency is unchanged.
            PyMemoContains {
                // The call's argument values: one parameter's value, or the
                // tuple of several.
                key: one,
                // The function's store.
                cache: [$crate::PyMemoCache],
                // The function's result type, the store's value type.
                value_ty: (ty),
            }
                runs(vec![Runs::Anything])
                => (format!("py_memo_contains {}, {key} : {value_ty}", cache.function));
            // The result a Python memoized function's store holds for `key`,
            // which [`ExprKind::PyMemoContains`] has just found there. An LRU
            // store marks the entry most recently used, as a `CPython` hit does.
            PyMemoGet {
                // The call's argument values.
                key: one,
                // The function's store.
                cache: [$crate::PyMemoCache],
                // The function's result type, the store's value type.
                value_ty: (ty),
            }
                runs(vec![Runs::Anything])
                => (format!("py_memo_get {}, {key} : {value_ty}", cache.function));
            // Store the result a Python memoized function computed for `key`,
            // after the call returned. An unbounded store sets it (replacing
            // a result a recursive call stored for the same key, as `CPython`'s
            // unbounded wrapper does); a bounded one keeps the entry a
            // recursive call stored, and otherwise evicts its least recently
            // used entry when full, as `CPython`'s `bounded_lru_cache_wrapper`
            // does. Returns `None`.
            PyMemoStore {
                // The call's argument values.
                key: one,
                // The result the function returned.
                value: one,
                // The function's store.
                cache: [$crate::PyMemoCache],
                // The function's result type, the store's value type.
                value_ty: (ty),
            }
                runs(vec![Runs::Anything])
                => (format!("py_memo_store {}, {key}, {value} : {value_ty}", cache.function));
            // Extend a dictionary with entries from another dictionary and return `None`.
            DictUpdate {
                // Dictionary value to mutate.
                dict: one,
                // Dictionary supplying entries to copy.
                other: one,
            }
                moves(Some(Moves::new(&[MAP, MAP], READ)))
                mutates(Some(dict))
                runs(vec![Runs::own_getters([other]), Runs::compares([dict])])
                => (format!("dict_update {dict}, {other}"));
            // Merge source dictionaries into a target dictionary and return the target.
            DictAssign {
                // Dictionary receiving copied entries.
                target: one,
                // Dictionaries supplying entries to copy.
                sources: many,
                // How the entries are written.
                merge: [$crate::RecordMerge],
            }
                mutates(Some(target))
                runs(vec![Runs::accessors([target].into_iter().chain(sources))])
                => (format!("dict_assign {target}, [{}], {merge}", sources.join(", ")));
            // Attach object-literal properties to a callable JavaScript value.
            CallableObjectAssign {
                // Callable value receiving the properties.
                callable: one,
                // Static property values to attach.
                props: symbol_pairs,
                // Record-typed source values whose own enumerable entries are copied
                // onto the callable object at runtime (e.g. `Object.assign(fn, def)`
                // where `def` is a record variable rather than an object literal).
                spreads: many,
            }
                runs(vec![Runs::Anything])
                => (
                    format!(
                        "callable_object_assign {callable}, {{{}}}{}",
                        props.join(", "),
                        tail(", ...", ", ...", &spreads)
                    )
                );
            // Build a record from an object literal with spreads at a record
            // type (`{ ...defaults, ...options, origin: "*" }`), the typed
            // form of the spread (`smelt-frontend-ts`, `typed_spread`).
            //
            // Every operand is a local the frontend bound in source order, so
            // building the record has no effect of its own. A declared field
            // takes its value from `entries` when some property always writes
            // it (the last such writer), and is absent otherwise; then each
            // `copies` pair, in source order, writes the field from the spread
            // source when the source carries that key, as JavaScript's spread
            // copies only the source's own keys. An optional field stored
            // with its presence (`smelt_mir::presence`) keeps the source's
            // presence: `{ ...{} }` leaves it absent and `{ ...{ f: undefined } }`
            // makes it present `undefined`. `sources` are the spread sources
            // in source order: their properties the target type does not
            // declare (a typed JSON decode's undeclared keys,
            // `smelt_mir::json_extras`) are the record's too.
            RecordSpread {
                // Fields some property always writes, with the final value.
                entries: symbol_pairs,
                // Optional fields a spread source writes when it carries the
                // key: `(field, source record)`, in source order.
                copies: symbol_pairs,
                // Every spread source, in source order.
                sources: many,
                // The properties of the literal in source order: the field an
                // explicit one names, or `None` for the next of `sources`.
                // JavaScript lists the record's own keys as they were first
                // written.
                written: [Vec<Option<$crate::Symbol>>],
            } runs(vec![Runs::Spreads(sources)])
                => (format!(
                    "record_spread {{{}}} copies [{}] sources [{}] written {written:?}",
                    entries.join(", "),
                    copies.join(", "),
                    sources.join(", ")
                ));
            // Return a shallow copy of a dictionary.
            DictCopy {
                // Dictionary value to copy.
                dict: one,
            } runs(vec![Runs::own_getters([dict])])
                moves(Some(Moves::new(&[T], T)))
                => (format!("dict_copy {dict}"));
            // Project keys, values, or entries from a dictionary.
            DictProjection {
                // Projection to apply.
                op: [$crate::DictProjectionOp],
                // Dictionary value to project.
                dict: one,
            } runs(match op {
                    $crate::DictProjectionOp::Values | $crate::DictProjectionOp::Entries => vec![Runs::own_getters([dict])],
                    $crate::DictProjectionOp::FromEntries => vec![Runs::converts([dict])],
                    $crate::DictProjectionOp::Keys
                    | $crate::DictProjectionOp::OwnKeys
                    | $crate::DictProjectionOp::OwnNames
                    | $crate::DictProjectionOp::ForInKeys
                    | $crate::DictProjectionOp::Symbols => Vec::new(),
                })
                moves(match op {
                    $crate::DictProjectionOp::Keys | $crate::DictProjectionOp::ForInKeys => {
                        Some(Moves::new(&[SEEN_MAP], LIST))
                    }
                    $crate::DictProjectionOp::Values => Some(Moves::new(&[MAP], OTHER_LIST)),
                    $crate::DictProjectionOp::Entries => Some(Moves::new(&[MAP], ENTRIES)),
                    $crate::DictProjectionOp::FromEntries => Some(Moves::new(&[ENTRIES], MAP)),
                    $crate::DictProjectionOp::OwnKeys
                    | $crate::DictProjectionOp::OwnNames
                    | $crate::DictProjectionOp::Symbols => Some(Moves::new(&[READ], READ)),
                })
                fresh(true)
                => (format!("dict_{op} {dict}"));
            // How many properties have been taken from an object so far, for
            // `EnumeratedKeyKept`.
            RemovalCount {
                // The object.
                object: one,
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("removal_count {object}"));
            // Whether a key `for...in` listed when it began is still one of
            // the object's: JavaScript does not visit a property deleted before
            // its turn. Nothing was, and the key need not be looked up, while
            // the object's `RemovalCount` is what it was.
            EnumeratedKeyKept {
                // The object, as it is now.
                object: one,
                // The key.
                key: one,
                // The object's `RemovalCount` when the loop began, where the
                // object counts them.
                since: opt,
            } changes(nothing)
                moves(Some(Moves::new(&[READ, READ, READ], READ)))
                => (format!("enumerated_key_kept {object}[{key}]{}", if let Some(count) = since { format!(" since={count}") } else { String::new() }));
            // Whether a walk over a `Map`, `Set` or `dict` is at an entry:
            // `CollectionNext` answered a position, not that nothing is left.
            // It reads only the position, never the collection.
            WalkGoesOn {
                // The position the walk is at.
                position: one,
            } changes(nothing)
                => (format!("walk_goes_on {position}"));
            // The first position after `after` that still holds an entry, or
            // the first one of all without it. When there is none the answer is
            // a position no entry ever has (`WalkGoesOn`). A loop asks after its
            // body ran, so it reaches entries added while it runs. A position is the number of entries added before
            // this one: deleting never changes it, so a loop that holds one
            // skips nothing and repeats nothing when entries go away under it.
            CollectionNext {
                // Whether the collection is a set rather than a map.
                set: [bool],
                // The collection.
                collection: one,
                // The position the walk is at.
                after: opt,
                // Whether the loop is proven to leave the collection as it is.
                // Its places in the storage are then the positions.
                unwritten: [bool],
            } changes(nothing)
                moves(Some(Moves::new(&[READ, READ], READ)))
                => (format!("collection_next set={set}{} {collection}{}", if *unwritten { " unwritten" } else { "" }, after.map_or_else(String::new, |after| format!(" after {after}"))));
            // `CollectionNext` for a loop over a Python `dict` or `set`, which
            // raises `RuntimeError` when the collection changed size since the
            // loop began, or (a `dict`) offers more keys than it had then.
            CheckedCollectionNext {
                // Whether the collection is a set rather than a dict.
                set: [bool],
                // The collection.
                collection: one,
                // The position the walk is at.
                after: one,
                // The number of entries when the loop began.
                size: one,
                // The number of entries the loop has visited.
                seen: one,
            } changes(nothing)
                moves(Some(Moves::new(&[READ, READ, READ, READ], READ)))
                fallible(true)
                => (format!("checked_collection_next set={set} {collection} after {after} size={size} seen={seen}"));
            // The key, value or `[key, value]` entry at a position of a `Map`
            // or `dict`, or the member of a set, read live. A loop reads its
            // items this way, at a position where the walk goes on
            // (`WalkGoesOn`), with no iterator object or resume call.
            CollectionAt {
                // What the item is: a key, a value or an entry.
                op: [$crate::DictProjectionOp],
                // Whether the collection is a set rather than a map.
                set: [bool],
                // The collection.
                collection: one,
                // The position, one that holds an entry.
                index: one,
                // Whether the position is one of an `unwritten` walk.
                unwritten: [bool],
            } changes(nothing)
                moves(match (op, set) {
                    ($crate::DictProjectionOp::Keys | $crate::DictProjectionOp::Values, true) => {
                        Some(Moves::new(&[LIST, READ], T))
                    }
                    ($crate::DictProjectionOp::Keys, false) => Some(Moves::new(&[MAP, READ], T)),
                    ($crate::DictProjectionOp::Values, false) => Some(Moves::new(&[MAP, READ], U)),
                    ($crate::DictProjectionOp::Entries, false) => Some(Moves::new(&[MAP, READ], MAP)),
                    _ => None,
                })
                => (format!("collection_at {op} set={set}{} {collection}[{index}]", if *unwritten { " unwritten" } else { "" }));
            // A live, single-pass iterator over a `Map` or `Set`
            // (`map.keys()`, `set.values()`, `map.entries()`), typed as a
            // generator of the collection's keys, values or entries.
            //
            // It reads the collection's store by insertion position at each
            // step, so it sees entries added after it was made, as
            // JavaScript's does; it has `next()`, is consumed once by
            // `for...of`/spread/`Array.from`, and is its own iterator.
            CollectionIterator {
                // What each step yields: keys, values or `[key, value]` entries.
                op: [$crate::DictProjectionOp],
                // Whether the collection is a `Set` (its members are both its
                // keys and its values) rather than a `Map`.
                set: [bool],
                // Whether a change of size while the iterator is in use raises,
                // as Python's iterators do, instead of being followed.
                checked: [bool],
                // The collection.
                collection: one,
            } changes(nothing)
                moves(match (op, set) {
                    ($crate::DictProjectionOp::Keys | $crate::DictProjectionOp::Values, true) => {
                        Some(Moves::new(&[LIST], Moved::Of(&[T, READ, READ])))
                    }
                    ($crate::DictProjectionOp::Keys, false) => {
                        Some(Moves::new(&[MAP], Moved::Of(&[T, READ, READ])))
                    }
                    ($crate::DictProjectionOp::Values, false) => {
                        Some(Moves::new(&[MAP], Moved::Of(&[U, READ, READ])))
                    }
                    ($crate::DictProjectionOp::Entries, false) => {
                        Some(Moves::new(&[MAP], Moved::Of(&[MAP, READ, READ])))
                    }
                    _ => None,
                })
                fresh(true)
                => (format!("collection_iterator {op} set={set} checked={checked} {collection}"));
            // A live iterator over an array's positions, elements or pairs of
            // both (`arr.keys()`, `arr.values()`, `arr[Symbol.iterator]()`,
            // `arr.entries()`), typed as a generator of them: a position on the
            // array, which it reads at each step, so it sees elements pushed
            // after it was made, as JavaScript's array iterator does.
            ListIterator {
                // What a step answers.
                op: [$crate::ListProjectionOp],
                // The array.
                list: one,
            } changes(nothing)
                moves(Some(match op {
                    $crate::ListProjectionOp::Keys => Moves::new(&[READ], READ),
                    $crate::ListProjectionOp::Values => {
                        Moves::new(&[LIST], Moved::Of(&[T, READ, READ]))
                    }
                    $crate::ListProjectionOp::Entries => {
                        Moves::new(&[LIST], Moved::Of(&[Moved::Of(&[READ, T]), READ, READ]))
                    }
                }))
                => (format!("list_iterator {op} {list}"));
            // Split a string into a list of strings.
            StringSplit {
                // String value to split.
                haystack: one,
                // Separator string.
                separator: one,
                // Optional maximum number of pieces.
                limit: opt,
            } runs(vec![Runs::converts([haystack, separator].into_iter().chain(limit))])
                fresh(true)
                => (format!("string_split {}, {}, {}", haystack, separator, opt(&limit)));
            // Convert a string into a list of one-character strings.
            StringChars {
                // String value to expand.
                haystack: one,
            } runs(vec![Runs::converts([haystack])])
                fresh(true)
                => (format!("string_chars {haystack}"));
            // The UTF-8 length of a Python `str`: where a walk over its
            // characters ends, and how far one character moves it (see
            // `PyStrCharAt`).
            PyStrByteLen {
                // The text.
                text: one @READ,
            } changes(nothing)
                => (format!("py_str_byte_len {text}"));
            // The one-character string that starts at a byte offset of a
            // Python `str`. A walk reads it from offset 0 and moves by the
            // `PyStrByteLen` of what it read, so every step costs one
            // character and never a count from the start.
            PyStrCharAt {
                // The text.
                text: one @READ,
                // The offset of a character, a `usize` below the byte length.
                byte: one @READ,
            } changes(nothing)
                => (format!("py_str_char_at {text}[byte {byte}]"));
            // Python's `text[start:end]`: the code points between two bounds,
            // each clamped to the text, a negative one counted from its end.
            PyStrSlice {
                // The text.
                text: one @READ,
                // The first code point, `None` for the start.
                start: opt @READ,
                // The code point after the last, `None` for the end.
                end: opt @READ,
            } changes(nothing)
                => (format!("py_str_slice {text}, {}, {}", opt(&start), opt(&end)));
            // Join a list of strings with a separator string.
            StringJoin {
                // String items to join.
                items: one @RECV,
                // Separator string.
                separator: one @READ,
            } runs(vec![Runs::converts([items, separator])])
                moves(Some(Moves::new(&[READ, READ], READ)))
                => (format!("string_join {items}, {separator}"));
            // Serialize a JSON-compatible value to a JSON string.
            JsonStringify {
                // Value to serialize.
                value: one @READ,
                // The source `replacer`: a function or an array of keys
                // (`None` when the source passed none, `null` or `undefined`).
                replacer: opt,
            } runs(vec![Runs::Converts(Conversion::Json, vec![value]), if replacer.is_some() { Runs::Anything } else { Runs::own_getters([value]) }])
                moves(replacer.is_none().then_some(Moves::new(&[READ], READ)))
                => (format!("json_stringify {value}{}", tail(", ", ", ", &replacer.iter().cloned().collect::<Vec<_>>())));
            // The `space` argument of `JSON.stringify(value, replacer, space)`:
            // re-indent compact JSON `text` the way JavaScript lays out an indented
            // result. `space` is the source argument (a number clamped to 10, a
            // string cut to 10 characters; anything else means no indentation).
            JsonIndent {
                // The compact JSON text.
                text: one @READ,
                // The source `space` argument.
                space: one @READ,
            } runs(vec![Runs::converts([text, space])])
                => (format!("json_indent {text}, {space}"));
            // The text one argument of a `console` call has under a directive
            // of the call's format string.
            ConsoleText {
                // The directive that takes the argument.
                directive: [$crate::ConsoleDirective],
                // The argument.
                value: one @READ,
            } runs(vec![Runs::converts([value])])
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("console_text %{} {value}", directive.letter()));
            // Perform a blocking HTTP GET request and return response text.
            HttpGetText {
                // URL to request.
                url: one,
            } runs(vec![Runs::converts([url])])
                => (format!("http_get_text {url}"));
            // Read the current timestamp in milliseconds.
            DateNow hidden(clock)
                => ("date_now".to_owned());
            // Configure the timestamp returned by JavaScript `Date.now()`.
            DateSetNow {
                // Timestamp or Date-compatible value to use as the mocked clock.
                timestamp: one,
            } stores(true)
                runs(vec![Runs::converts([timestamp])])
                => (format!("date_set_now {timestamp}"));
            // Restore the real JavaScript `Date.now()` clock.
            DateResetNow stores(true)
                => ("date_reset_now".to_owned());
            // JavaScript `date.getTimezoneOffset()`: minutes from local time to
            // UTC at the date's instant in the process time zone (`TZ`), or the
            // value a test spy configured (`DateSetTimezoneOffset`).
            DateTimezoneOffset {
                // Timestamp in milliseconds.
                timestamp_ms: one,
            } runs(vec![Runs::converts([timestamp_ms])])
                => (format!("date_timezone_offset {timestamp_ms}"));
            // Configure the return value observed by `Date.prototype.getTimezoneOffset`.
            DateSetTimezoneOffset {
                // Offset from UTC in minutes.
                offset: one,
            } stores(true)
                runs(vec![Runs::converts([offset])])
                => (format!("date_set_timezone_offset {offset}"));
            // Restore the default `Date.prototype.getTimezoneOffset` implementation.
            DateResetTimezoneOffset stores(true)
                => ("date_reset_timezone_offset".to_owned());
            // Construct a stateful Vitest `vi.fn([impl])` mock: a callable erased
            // object that records calls and serves configured one-shot/default
            // outcomes (`mockReturnValue`, `mockResolvedValue`, `mockRejectedValueOnce`, ...).
            VitestMockFn {
                // Optional wrapped implementation used as the default outcome.
                implementation: opt,
            } changes(nothing)
                => (
                    implementation.map_or_else(
                        || "vitest_mock_fn".to_owned(),
                        |implementation| format!("vitest_mock_fn {implementation}"),
                    )
                );
            // Whether a Vitest mock's recorded call count equals `count`
            // (`expect(mock).toHaveBeenCalledTimes(count)`); true means the
            // assertion holds. Non-mock values pass vacuously (documented compat).
            VitestMockCalledTimes {
                // The (possibly non-mock) actual value under assertion.
                mock: one,
                // Expected call count.
                count: one,
            } hidden(mocks)
                => (format!("vitest_mock_called_times {mock} {count}"));
            // Whether a Vitest mock recorded a call whose arguments deep-equal
            // `args` (`expect(mock).toHaveBeenCalledWith(...)`); true means the
            // assertion holds. When `last` is set, only the most recent recorded
            // call is compared (`toHaveBeenLastCalledWith(...)`). Non-mock values
            // pass vacuously (documented compat).
            VitestMockCalledWith {
                // The (possibly non-mock) actual value under assertion.
                mock: one,
                // Expected call arguments.
                args: many,
                // Compare only the most recent recorded call (`toHaveBeenLastCalledWith`).
                last: [bool],
            } runs(vec![Runs::own_getters([mock].into_iter().chain(args))])
                => (
                    format!(
                        "vitest_mock_called_with{} {} [{}]",
                        if *last { "_last" } else { "" },
                        mock,
                        args.join(", ")
                    )
                );
            // Whether an assertion-library rule holds for erased operands
            // (chai's `include`, an inline snapshot); the first argument is the
            // value under assertion.
            TestRuntimeCheck {
                // The rule's name in `smelt_test_check`.
                check: [String],
                // The actual value, then the expected arguments.
                args: many,
            } runs(vec![Runs::Anything])
                => (format!("test_runtime_check {check} [{}]", args.join(", ")));
            // The `fc` object of the `fast-check` model.
            FastCheckNamespace changes(nothing)
                => ("fast_check_namespace".to_owned());
            // `test.prop(arbitraries, parameters)(name, predicate)`: run the property.
            FastCheckRun {
                // The arbitraries: an array of positional ones, or one record.
                arbitraries: one,
                // The property body.
                predicate: one,
                // `numRuns`, `seed`.
                parameters: opt,
            } runs(vec![Runs::Anything])
                fallible(true)
                => (
                    parameters.map_or_else(
                        || format!("fast_check_run {arbitraries} {predicate}"),
                        |parameters| format!("fast_check_run {arbitraries} {predicate} {parameters}"),
                    )
                );
            // `vi.restoreAllMocks()`: undo every installed spy, newest first.
            VitestRestoreAllMocks stores(true)
                => ("vitest_restore_all_mocks".to_owned());
            // `vi.spyOn(target, name)`: replace `target[name]` with a recording mock
            // that forwards to the member's current value, and evaluate to that mock.
            //
            // The target is a real runtime object and the replacement is a real
            // insertion, so library code that later reads `target[name]` calls the
            // mock (and the mock calls the original). That is what makes the recorded
            // calls the ones the program actually made.
            VitestSpyOn {
                // The object whose member is replaced.
                target: one,
                // The member name.
                name: one,
            } stores(true)
                => (format!("vitest_spy_on {target} {name}"));
            // Whether two values are deep-equal under the vitest matcher rules
            // (`expect(a).toEqual(b)` where either side may hold an ASYMMETRIC
            // matcher).
            //
            // Distinct from an ordinary structural comparison because an asymmetric
            // matcher answers for itself: at every level of the walk, a value branded
            // `__smelt_asymmetric` is asked whether it matches its counterpart. That
            // rule belongs to the test harness only, so it must not reach
            // `SmeltUnknown`'s own `PartialEq`, which library code observes.
            VitestAsymmetricEqual {
                // The actual value under assertion.
                actual: one,
                // The expected value, possibly an asymmetric matcher or containing one.
                expected: one,
                // `toStrictEqual`: an own property holding `undefined` counts.
                // `toEqual` skips such properties on both sides, as Vitest does.
                strict: [bool],
            } runs(vec![Runs::own_getters([actual, expected])])
                => (format!("vitest_asymmetric_equal{} {actual} {expected}", if *strict { "_strict" } else { "" }));
            // Whether a Vitest mock's most recent recorded result deep-equals
            // `expected` after flattening a resolved promise
            // (`expect(mock).toHaveLastResolvedWith(...)`); true means the assertion
            // holds. Non-mock values pass vacuously (documented compat).
            VitestMockLastResolvedWith {
                // The (possibly non-mock) actual value under assertion.
                mock: one,
                // Expected resolved value.
                expected: one,
            } runs(vec![Runs::own_getters([mock, expected])])
                => (format!("vitest_mock_last_resolved_with {mock} {expected}"));
            // Create a date-fns-compatible date context function for an IANA time zone.
            DateTimezoneContext {
                // IANA time zone name.
                timezone: one,
            } runs(vec![Runs::converts([timezone])])
                => (format!("date_timezone_context {timezone}"));
            // Convert a timestamp in milliseconds to an ISO-8601 string.
            DateToIsoString {
                // Timestamp in milliseconds.
                timestamp_ms: one,
            } runs(vec![Runs::converts([timestamp_ms])])
                => (
                    hir: format!("date_to_iso {timestamp_ms}"),
                    mir: format!("date_to_iso_string {timestamp_ms}"),
                );
            // Convert a Date timestamp to the text of one of the local-time
            // string methods (`toString`, `toDateString`, `toTimeString` and
            // the `toLocale*String` family in the default `en-US` locale).
            DateToString {
                // Which method's text.
                style: [$crate::DateStringStyle],
                // Timestamp in milliseconds.
                timestamp_ms: one,
            } runs(vec![Runs::converts([timestamp_ms])])
                => (format!("date_to_string{} {timestamp_ms}", style.op_suffix()));
            // Convert a Date timestamp to `Date.prototype.toUTCString()` output, the
            // HTTP-date form (`Sun, 24 Dec 2000 10:30:59 GMT`).
            DateToUtcString {
                // Timestamp in milliseconds.
                timestamp_ms: one,
            } runs(vec![Runs::converts([timestamp_ms])])
                => (format!("date_to_utc_string {timestamp_ms}"));
            // Construct a timestamp in milliseconds from Date constructor parts:
            // local time for `new Date(y, m, ..)`, UTC for `Date.UTC(..)`.
            DateFromParts {
                // The time zone the parts are read in.
                zone: [$crate::DateZone],
                // Date constructor parts: year, month, date, hours, minutes, seconds, milliseconds.
                parts: many,
            } runs(vec![Runs::converts(parts)])
                => (format!("date_from_parts{} [{}]", zone.op_suffix(), parts.join(", ")));
            // Construct a timestamp in milliseconds from one JavaScript Date constructor value.
            DateFromValue {
                // Date constructor argument.
                value: one,
            } runs(vec![Runs::converts([value])])
                => (format!("date_from_value {value}"));
            // Read a date component from a timestamp, in local time
            // (`getHours`) or UTC (`getUTCHours`).
            DateGetPart {
                // Component to read.
                part: [$crate::DatePart],
                // The time zone the component is read in.
                zone: [$crate::DateZone],
                // Timestamp in milliseconds.
                timestamp_ms: one,
            } runs(vec![Runs::converts([timestamp_ms])])
                => (format!("date_get_{part:?}{} {timestamp_ms}", zone.op_suffix()));
            // Raise an object's integrity level (`Object.preventExtensions`,
            // `seal`, `freeze`; `op` is one of those three). Answers nothing: the
            // call's value, its argument, is the target itself.
            ObjectIntegritySet {
                // The object; a primitive has no level to raise.
                object: one,
                // Which level.
                op: [$crate::IntegrityOp],
            }
                moves(Some(Moves::new(&[T], T)))
                // The level is state every later test and guard reads.
                runs(vec![Runs::Anything])
                => (format!("object_integrity_set_{op:?} {object}"));
            // `Object.isExtensible`/`isSealed`/`isFrozen` (`op`) of a value.
            ObjectIntegrityTest {
                // The value tested; a primitive is frozen and sealed, never extensible.
                object: one,
                // Which test.
                op: [$crate::IntegrityOp],
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("object_integrity_test_{op:?} {object}"));
            // Check that an object admits a change of its properties before it is
            // made; throws the strict-mode `TypeError` when the object's integrity
            // level refuses it. Only in a crate that sets integrity levels.
            ObjectIntegrityGuard {
                // The object about to change.
                object: one,
                // The change.
                change: [$crate::PropertyChange],
                // The operands of the change.
                args: many,
            } runs(args.first().map(|key| Runs::Names(object, key)).into_iter().collect())
                fallible(true)
                call("@object_integrity_guard".to_owned())
                moves(Some(Moves::new(&[READ, READ], READ)))
                => (format!("object_integrity_guard_{change:?} {object} [{}]", args.join(", ")));
            // A freshly constructed `Map`/`Set` (a `JsMap`/`Set` value) made a
            // `WeakMap`/`WeakSet`: the same keyed store, but an instance of the weak
            // class only, erased under its own marker.
            WeakCollection {
                // The new map or set.
                collection: one,
            } changes(nothing)
                => (format!("weak_collection {collection}"));
            // Store a new time value into a date in place (`setTime`), answering
            // the stored time value (`NaN` for an Invalid Date), as JavaScript does.
            DateSetTime {
                // The date written: every alias of it observes the new time value.
                date: one,
                // Replacement time value in milliseconds since the epoch.
                time_ms: one,
            } stores(true)
                runs(vec![Runs::converts([time_ms])])
                => (format!("date_set_time {date}, {time_ms}"));
            // Replace a date component in place, in local time (`setHours`) or
            // UTC (`setUTCHours`), answering the stored time value.
            DateSetPart {
                // Component to replace.
                part: [$crate::DatePart],
                // The time zone the component is replaced in.
                zone: [$crate::DateZone],
                // Timestamp in milliseconds.
                timestamp_ms: one,
                // Replacement values accepted by the corresponding JS setter.
                values: many,
            } stores(true)
                runs(vec![Runs::converts([timestamp_ms].into_iter().chain(values))])
                => (format!("date_set_{part:?}{} {timestamp_ms}, [{}]", zone.op_suffix(), values.join(", ")));
            // Extract a parsed URL field.
            UrlField {
                // URL field to extract.
                field: [$crate::UrlField],
                // URL string to parse.
                url: one,
            } changes(nothing)
                => (
                    hir: format!("url_{field:?} {url}"),
                    mir: format!("url_{} {url}", field.text()),
                );
            // Construct a modeled host `Blob` or `File` record from constructor
            // arguments (`new Blob(parts?, options?)` / `new File(parts, name, options?)`).
            //
            // `parts` is the erased `BlobPart` array (strings and other `Blob`/`File`
            // records); `blob_type` is the resolved MIME `type` string. `name` and
            // `last_modified` are present only for `File`, whose record additionally
            // carries the `__smelt_file` marker on top of `__smelt_blob` so
            // `file instanceof Blob` observes the host subtype relationship. The
            // runtime helper concatenates part contents and stores the UTF-8 byte
            // `size`, so `.size`/`.type`/`.name` reads observe real values.
            BlobFromParts {
                // `BlobPart` array: string parts, blob parts, or an erased mixed array.
                parts: one,
                // Resolved MIME `type` string.
                blob_type: one,
                // `File` name; present only for `new File(...)`, which also stamps
                // the `__smelt_file` marker on top of `__smelt_blob`.
                name: opt,
                // `File` options `lastModified` milliseconds, when spelled.
                last_modified: opt,
            } runs(vec![Runs::converts([parts, blob_type].into_iter().chain(name).chain(last_modified))])
                => (
                    format!(
                        "blob_from_parts {parts}, {blob_type}, {}, {}",
                        name.unwrap_or_else(|| "none".to_owned()),
                        last_modified.unwrap_or_else(|| "none".to_owned())
                    )
                );
            // Apply a `Blob`/`File` member to a concrete receiver.
            BlobOp {
                // Which member this reads or calls.
                op: [$crate::BlobOp],
                // The `Blob` receiver.
                blob: one,
                // Operation arguments (`slice`'s range and content type, or none).
                args: many,
            } runs(vec![Runs::converts(args)])
                => (format!("blob_{op} {}{}", blob, tail(" ", ", ", &args)));
            // Construct a modeled host object of a *registry* identity from its
            // constructor arguments (`new ArrayBuffer(8)`, `new DataView(buf, 1, 2)`).
            //
            // The distinguishing feature is that this lowers to the *same* runtime
            // constructor the reflected `Object.getPrototypeOf(x).constructor` path
            // calls. JavaScript clone idioms reach a host constructor both ways —
            // directly (`new DataView(v.buffer.slice(0), v.byteOffset, v.byteLength)` in
            // es-toolkit's `cloneDeepWith`) and reflectively (`new Constructor(...)` in
            // its `clone`) — so a record built one way has to be indistinguishable from
            // one built the other. Routing both through one runtime helper is what makes
            // that true by construction instead of by two hand-matched lowerings.
            //
            // `class_name` is the host constructor's registry class name (`"DataView"`);
            // `args` are the spelled constructor arguments, erased.
            HostConstruct {
                // Host constructor's registry class name (`"ArrayBuffer"`, `"DataView"`).
                class_name: [String],
                // Spelled constructor arguments, erased.
                args: many @CALLED,
            } runs(vec![Runs::calls(args), Runs::converts(args)])
                => (
                    {
                        let args_text = args;
                        format!("host_construct {class_name}({})", args_text.join(", "))
                    }
                );
            // The single interned value for a global builtin *name* used as a value
            // (`Blob`, `ArrayBuffer`, `Math`, `JSON`).
            //
            // JavaScript exposes one object per global name, so `Blob === Blob` and
            // `blob.constructor === Blob` both hold. Building a fresh record per
            // reference — which is what a plain object literal does, since records mint
            // an identity on construction — makes both comparisons `false`. The runtime
            // helper caches one record per name, and it is the value a host-marker
            // record's `.constructor` resolves to, so the two spellings meet.
            //
            // For a name that also names a modeled host *constructor*, the interned
            // record additionally carries a `__smelt_call` slot, so `new Ctor(...)`
            // through a captured reference constructs rather than answering `null`.
            BuiltinNamespace {
                // The global builtin's source name (`"Blob"`, `"Math"`).
                name: [String],
            } changes(nothing)
                => (format!("builtin_namespace {name}"));
            // The value of an import or global Smelt has no model for.
            //
            // Nothing is known of it, so it stands in for itself: every member
            // read and every call answers it. Any other value that holds no
            // function throws `TypeError` when called.
            UnmodeledImport changes(nothing)
                => ("unmodeled_import".to_owned());
            // The JavaScript `arguments` object of the enclosing non-arrow function,
            // built from that function's own parameters.
            //
            // `arguments` is an array-like exotic object: its *elements* are the actual
            // call arguments under index keys, and its `length` is non-enumerable, so
            // `Object.keys(arguments)` is `["0", "1", ...]` with no `"length"`. Code that
            // compares an `arguments` object against a plain object
            // (`isEqual(toArgs([1, 2, 3]), { 0: 1, 1: 2, 2: 3 })`) depends on exactly
            // that key set, so a `{ length: n }` stand-in cannot stand in.
            //
            // Smelt reconstructs the object from the parameters the enclosing function
            // declared: `fixed` are the positional parameter reads, and `rest` is the
            // rest parameter's list, flattened onto the end. A function whose parameters
            // fully describe its call arguments — which is every function whose
            // `arguments` Smelt can see — reproduces the object exactly.
            ArgumentsObject {
                // Positional parameter reads, in declaration order.
                fixed: many,
                // The rest parameter's list, flattened onto the end when present.
                rest: opt,
            } changes(nothing)
                => (
                    format!(
                        "arguments_object [{}], {}",
                        fixed.join(", "),
                        rest.unwrap_or_else(|| "none".to_owned())
                    )
                );
            // Read the current value of a modeled host constructor's global override
            // slot (`globalThis.<class>`), for a host name the crate reassigns
            // somewhere (see the host-global override plan).
            //
            // When the slot is `Native` the read yields a *native-handle* marker record
            // (`{ "__smelt_native_ctor": true, "name": "<class>" }`) — an identity token
            // used for save/restore, not a callable. When the slot has been overridden
            // the read yields the stored value (a constructor value, or JS `undefined`
            // when set absent). Evaluates to a tagged dynamic value.
            HostGlobalRead {
                // Modeled host constructor whose override slot is read.
                class: (sym "class"),
            } hidden(globals)
                => (format!("host_global_read {class}"));
            // Write `value` into a modeled host constructor's global override slot
            // (`globalThis.<class> = value`). Evaluates to the stored value so the
            // assignment composes as an expression.
            //
            // The runtime write helper classifies the stored value: JS `undefined`
            // makes the slot `Absent`; a value carrying the native-handle marker
            // restores the slot to `Native`; a function / class-constructor value makes
            // the slot hold that constructor (`Ctor`).
            HostGlobalWrite {
                // Modeled host constructor whose override slot is written.
                class: (sym "class"),
                // The value being stored.
                value: one,
            } stores(true)
                => (format!("host_global_write {class} = {value}"));
            // Whether a modeled host constructor's global override slot is currently
            // *present* (`typeof <class> !== 'undefined'` folding for a reassigned host
            // name). `false` only when the slot has been overridden to JS `undefined`
            // (`Absent`); `true` for `Native` and any `Ctor` override. Bool-typed.
            HostGlobalPresent {
                // Modeled host constructor whose override slot presence is tested.
                class: (sym "class"),
            } hidden(globals)
                => (format!("host_global_present {class}"));
            // Select a first-class function value from a static string-keyed table.
            FunctionTableLookup {
                // String key used to select the function.
                key: one,
                // Function values keyed by source object field text.
                cases: {String},
            } runs(vec![Runs::converts([key])])
                => (
                    format!(
                        "function_table_lookup {key} {{{}}}",
                        cases
                            .iter()
                            .map(|(case_key, value)| format!("{case_key:?}: {value}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                );
            // Test whether a value is an instance of a class.
            //
            // When the program reassigns the class's host global
            // (`globalThis.File = undefined`), the binding `instanceof` reads
            // can hold a non-constructor at run time, and JavaScript then
            // throws `TypeError` ("Right-hand side of 'instanceof' is not
            // callable"): such a check is fallible.
            InstanceOf {
                // Value being tested. Kept as an operand so side effects are evaluated before the check.
                value: one @READ,
                // Target class symbol.
                class: [$crate::Symbol],
                // Whether `class` names a host global the crate reassigns, so
                // the check reads a binding that may not be callable.
                // Frontends write `false`; MIR lowering sets it from the
                // crate's `HostGlobalWrite`s, which may sit in another module.
                rebound: [bool],
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                fallible(*rebound)
                call("@instanceof_rebound".to_owned())
                => (format!(
                    "instanceof {}, class{}{}",
                    value,
                    class.0,
                    if *rebound { " (rebound)" } else { "" }
                ));
            // A static member reached through a RECEIVER class: `this.count`,
            // `this.count = v`, `new this()`, `this.m()` or `this` inside a
            // static method of `class` (`receiver` is `None`: the class the
            // method was called on), or a static method called through a class
            // that inherits it (`Sub.bump()`, `receiver` is `Some(Sub)`).
            // JavaScript binds a static method's `this` to the class it was
            // called on, so the member resolves on that class.
            StaticDispatch {
                // The class the member is reached on; `None` for the static
                // method's own `this`.
                receiver: [Option<$crate::Symbol>],
                // The class whose static method body (or inherited static) the
                // member belongs to: `this`'s declared class.
                class: [$crate::Symbol],
                // Which member.
                member: [$crate::StaticMember],
                // The type arguments of the method or class it reaches.
                type_args: [$crate::TypeArguments],
                // The member's arguments (a written value, constructor or
                // method arguments).
                args: many,
            } runs(vec![Runs::Anything])
                // A static method or constructor body may throw; a static
                // field read or write and the class value do not.
                fallible(matches!(
                    member,
                    $crate::StaticMember::Construct
                        | $crate::StaticMember::Call(_)
                        | $crate::StaticMember::Super(_)
                ))
                call(format!("@static_dispatch_{member:?}"))
                => (format!(
                    "static_dispatch {receiver:?}.{member:?}{type_args}({}) of class{}",
                    args.join(", "),
                    class.0
                ));
            // A class used as a value: the runtime constructor object.
            //
            // `instanceof`, `new` and `.name` read it at run time, which is the
            // dynamic boundary: which class a slot holds is not a static fact.
            ClassValue {
                // The class.
                class: [$crate::Symbol],
                // The closure constructing an instance, when the class's
                // constructor signature is known where the value is read.
                constructor: opt,
            } changes(nothing)
                => (format!("class_value class{} {constructor:?}", class.0));
            // JavaScript `value instanceof target` where `target` is a function VALUE
            // rather than a nominal class name (`OrdinaryHasInstance`).
            //
            // The answer is a prototype-chain walk: `value`'s chain is followed link by
            // link and each link compared by reference against the target's own
            // `prototype` property. A nominal class target keeps
            // [`ExprKind::InstanceOf`], whose marker probe already knows the class
            // identity at compile time; this node is for the case where the constructor
            // is only known at runtime, which is every plain function used as one.
            InstanceOfValue {
                // The value whose prototype chain is walked.
                value: one,
                // The constructor function value whose `prototype` is looked for.
                target: one,
            } runs(vec![Runs::calls([target])])
                => (format!("instanceof {value}, {target}"));
            // Test the runtime tag of a TypeScript `unknown` value.
            UnknownIs {
                // Value being tested.
                value: one @READ,
                // Runtime tag to check.
                kind: [$crate::UnknownKind],
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("unknown_is {kind:?} {value}"));
            // Whether a value of a concrete union (or an optional) currently
            // holds one of `arms`, members of its static type: Python's
            // `isinstance(x, int)` on an `x: int | str`. `None` among `arms`
            // is the absent value of an optional.
            UnionArmTest {
                // Value being tested.
                value: one @READ,
                // The member types that pass.
                arms: [Vec<$crate::TypeId>],
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("union_arm_test {value} {arms:?}"));
            // Return the JavaScript `typeof` string for a runtime-erased value.
            TypeofValue {
                // Value being classified.
                value: one @READ,
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("typeof {value}"));
            // Compute the opaque `Object.getPrototypeOf` sentinel for an erased value.
            //
            // Lowers to the `smelt_prototype_sentinel` runtime helper, which returns a
            // distinct string for arrays, plain objects, and class instances (and `null`
            // for null-prototype values), so prototype comparisons can tell a class
            // instance apart from a structurally identical plain object.
            PrototypeSentinel {
                // Value whose prototype sentinel is being computed.
                value: one,
                // Whether an own `__proto__` slot on the receiver shadows the answer.
                //
                // `Object.getPrototypeOf(v)` never consults own properties, so it sets
                // this to `false`. The `v.__proto__` accessor does: in JavaScript
                // `__proto__` is an accessor inherited from `Object.prototype`, so a
                // value with a null prototype (`Object.create(null)`) does not inherit
                // it and a `__proto__` write there stores an ordinary own property that
                // a later read must answer. Smelt represents a null-prototype object as
                // a plain erased object, so the own slot is the only observable trace of
                // that case and the accessor has to prefer it.
                own_slot_shadows: [bool],
            } changes(nothing)
                => (
                    if *own_slot_shadows {
                        format!("proto_accessor {value}")
                    } else {
                        format!("prototype_sentinel {value}")
                    }
                );
            // Box a primitive the way `Object(value)` does (objects pass through).
            //
            // Lowers to the `smelt_box_value` runtime helper. The wrapper it builds is
            // the same marker shape `new Number(..)` / `new Boolean(..)` /
            // `new String(..)` build, so both spellings share one representation.
            BoxPrimitive {
                // Value being boxed.
                value: one @ERASED,
            } changes(nothing)
                => (format!("box_primitive {value}"));
            // Create a fresh erased object from a runtime prototype value.
            //
            // Lowers to the `smelt_object_from_prototype` runtime helper. `Object.create`
            // must yield a NEW object, never the prototype it was handed: returning the
            // argument aliases the prototype (so `Object.assign(Object.create(p), o)`
            // would mutate `p`) and, when the prototype is one of the opaque
            // `"__smelt_proto:*"` sentinels produced by `PrototypeSentinel`, would hand
            // back a string where the source expects an object.
            ObjectFromPrototype {
                // Prototype the fresh object inherits from.
                prototype: one,
            } changes(nothing)
                => (format!("object_from_prototype {prototype}"));
            // Install a property-descriptor table onto an erased object.
            //
            // Lowers to the `smelt_define_properties` runtime helper, which is the
            // shared body of `Object.defineProperty` and `Object.defineProperties`:
            // both spellings hand a target object a map from property key to
            // descriptor, and differ only in whether that map has one entry or many.
            // Before this existed the two calls lowered to an opaque `null` and the
            // mutation was DROPPED, so a `cloneDeep` of a `defineProperties` result
            // came back missing every defined key.
            DefineProperties {
                // Object the properties are installed on; also the result value.
                target: one,
                // Erased object mapping property key to property descriptor.
                descriptors: one,
            }
                mutates(Some(target))
                runs(vec![Runs::own_getters([descriptors])])
                => (format!("define_properties {target} {descriptors}"));
            // `Reflect.defineProperty(target, key, descriptor)`: what
            // `Object.defineProperty` does, answering whether it could be done where
            // that throws.
            ReflectDefine {
                // Erased view of the object the property is defined on.
                target: one,
                // The property.
                key: one,
                // Its descriptor.
                descriptor: one,
            }
                mutates(Some(target))
                runs(vec![Runs::Names(target, key), Runs::own_getters([descriptor])])
                => (format!("reflect_define {target} {key} {descriptor}"));
            // `Object.getOwnPropertyDescriptor(target, key)`: a record of what the own
            // property holds and allows, `undefined` where there is none. Without a key
            // the object of all of them (`Object.getOwnPropertyDescriptors`).
            PropertyDescriptor {
                // Erased view of the object asked.
                target: one,
                // The property.
                key: opt,
            } runs(key.iter().map(|named| Runs::Names(target, named)).collect())
                => (format!("property_descriptor {target} {key:?}"));
            // `Reflect.get(target, key, receiver)`: the read `target[key]`, whose getter
            // runs with `receiver` as its `this`.
            ReflectGet {
                // Erased view of the object read.
                target: one,
                // The property.
                key: one,
                // What a getter of the property reads as `this`.
                receiver: one,
            } runs(vec![Runs::Names(target, key), Runs::accessors([target, receiver])])
                => (format!("reflect_get {target} {key} {receiver}"));
            // `Reflect.set(target, key, value)`: the write `target[key] = value`, which
            // answers whether it was made where the assignment throws.
            //
            // Lowers to the `smelt_reflect_set` runtime helper. A frozen property, a new
            // one of an object that takes none, and one with only a getter refuse it.
            ReflectSet {
                // Erased view of the object written to.
                target: one,
                // The property.
                key: one,
                // The value written.
                value: one,
                // The object that takes the value, and is `this` of a setter, where it
                // is not the target.
                receiver: opt,
            }
                mutates(Some(target))
                runs(vec![Runs::Names(target, key), Runs::accessors([target].into_iter().chain(receiver))])
                => (format!(
                    "reflect_set {target} {key} {value}{}",
                    receiver.map_or_else(String::new, |object| format!(" {object}"))
                ));
            // Set the `[[Prototype]]` of an erased object (`Object.setPrototypeOf`).
            //
            // Lowers to the `smelt_set_prototype_of` runtime helper, which records the
            // link every prototype read walks and, for a class prototype, the class
            // tag `instanceof` reads. It answers the target, as the `Object` static
            // does. A typed target cannot change type: it is erased into a new
            // object, so the call has no effect on it.
            SetPrototypeOf {
                // Object whose prototype is set; also the result value.
                target: one,
                // The new prototype: an object or `null`.
                prototype: one,
            } stores(true)
                => (format!("set_prototype_of {target} {prototype}"));
            // Extract a typed value from a TypeScript `unknown` value.
            UnknownCast {
                // Value being extracted.
                value: one @ERASED,
                // Type expected after extraction.
                target: (ty),
            } runs(vec![Runs::Extracts(value, *target)])
                => (format!("unknown_cast {value} as {target}"));
            // The first `count` items of an erased iterable (every item with
            // `None`), as a list: what array destructuring reads from a source
            // that is only known at run time. An iterator is stepped exactly
            // `count` times, as JavaScript's destructuring steps it, so a
            // generator does not run past the last item the pattern binds and
            // an infinite one still destructures.
            ErasedIterableTake {
                // Erased iterable to read from.
                value: one @ERASED,
                // How many items the pattern binds; `None` with a rest element.
                count: [Option<usize>],
            } runs(vec![Runs::Anything])
                => (format!("erased_iterable_take {value}, {count:?}"));
            // The iterator a `for...of` over an erased value steps, of the
            // expression's generator type: the one the value's own
            // `[Symbol.iterator]()` gives, else a walk over its items. A value
            // that is not iterable throws.
            ErasedIterate {
                // Erased iterable to step through.
                value: one @ERASED,
            } runs(vec![Runs::Anything])
                => (format!("erased_iterate {value}"));
            // The elements `Array.from` reads of a value whose type does not
            // say how: what it iterates, or what lies under the indices below
            // its `length`. The list is new; `null` and `undefined` throw.
            ErasedArrayLike {
                // Value to read from.
                value: one @ERASED,
            } runs(vec![Runs::Anything])
                => (format!("erased_array_like {value}"));
            // Convert a list into a set by collecting unique items.
            ListToSet {
                // List value to collect into a set.
                list: one @RECV,
            } runs(vec![Runs::Iterates(vec![list]), Runs::compares([list])])
                moves(Some(Moves::new(&[LIST], LIST)))
                => (format!("list_to_set {list}"));
            // Convert a list of key/value tuples into a dictionary.
            ListPairsToDict {
                // List of pair tuples to collect into a dictionary.
                list: one @RECV,
            } runs(vec![Runs::Iterates(vec![list]), Runs::compares([list])])
                moves(Some(Moves::new(&[ENTRIES], MAP)))
                => (format!("list_pairs_to_dict {list}"));
            // Convert a homogeneous tuple into a list.
            TupleToList {
                // Tuple value to collect into a list.
                tuple: one,
            } changes(nothing)
                moves(Some(Moves::new(&[Moved::Each(&T)], LIST)))
                fresh(true)
                => (format!("tuple_to_list {tuple}"));
            // Convert a homogeneous list into a statically-sized tuple.
            ListToTuple {
                // List value to collect into a tuple.
                list: one @RECV,
            } runs(vec![Runs::Iterates(vec![list])])
                moves(Some(Moves::new(&[LIST], Moved::Each(&T))))
                => (format!("list_to_tuple {list}"));
            // Convert a homogeneous tuple into a set by collecting unique items.
            TupleToSet {
                // Tuple value to collect into a set.
                tuple: one,
            } runs(vec![Runs::compares([tuple])])
                moves(Some(Moves::new(&[Moved::Each(&T)], LIST)))
                => (format!("tuple_to_set {tuple}"));
            // Read one statically-known tuple field by index.
            TupleIndex {
                // Tuple value to read from.
                tuple: one,
                // Zero-based tuple item index.
                index: [usize],
            } changes(nothing)
                => (format!("tuple_index {tuple}, {index}"));
            // Build a tuple from a statically-known slice of another tuple.
            TupleSlice {
                // Tuple value to slice.
                tuple: one,
                // Inclusive normalized start index.
                start: [usize],
                // Exclusive normalized end index.
                end: [usize],
            } changes(nothing)
                fresh(true)
                => (format!("tuple_slice {tuple}, {start}, {end}"));
            // Run a runtime-backed async operation.
            AsyncOp {
                // Operation to perform.
                op: [$crate::AsyncOp],
                // Operation inputs.
                args: many @CALLED,
            }
                runs(vec![if args.is_empty() { Runs::Anything } else { Runs::calls(args) }])
                => (format!("{op}({})", args.join(", ")));
            // One of the four ECMA-262 URI transcoding globals applied to `operand`:
            // `encodeURI`, `encodeURIComponent`, `decodeURI`, `decodeURIComponent`.
            // `op` carries which; see [`UriTranscodeOp`] for why one node covers all
            // four, and the `smelt_encode_uri*` / `smelt_decode_uri*` runtime helpers
            // for the exact character sets.
            UriTranscode {
                // Which of the four globals this is.
                op: [$crate::UriTranscodeOp],
                // String operand to transcode.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                fallible(op.is_fallible())
                call(match op {
                    $crate::UriTranscodeOp::Decode => "@decode_uri".to_owned(),
                    $crate::UriTranscodeOp::DecodeComponent => "@decode_uri_component".to_owned(),
                    $crate::UriTranscodeOp::Encode => "@encode_uri".to_owned(),
                    $crate::UriTranscodeOp::EncodeComponent => "@encode_uri_component".to_owned(),
                })
                => (format!("{op} {operand}"));
            // A call into a modeled Node host module (`path.join(..)`,
            // `createHash('sha256')`, `hash.update(..)`), resolved from the IMPORT the
            // callee names rather than from its spelling — see [`HostModuleOpKind`]
            // for each op's arguments and result type.
            HostModuleCall {
                // Which host function this call runs.
                op: [$crate::HostModuleOp],
                // Operation arguments, in the op's documented order.
                args: many,
            } stores(matches!(op, $crate::HostModuleOp::Hash(_)))
                runs(vec![Runs::calls(args), Runs::converts(args)])
                fallible(op.is_fallible())
                call(format!("@{}", op.name()))
                => (format!("{} {}", op.name(), args.join(" ")));
            // Read or write a component of a concrete `URL`, or take its
            // `searchParams`.
            UrlOp {
                // Which operation this is.
                op: [$crate::UrlOp],
                // The `URL` receiver.
                url: one,
                // The written value for a setter; empty otherwise.
                args: many,
            } stores(matches!(op, $crate::UrlOp::Set(_)))
                runs(vec![Runs::converts(args)])
                fallible(matches!(op, $crate::UrlOp::Set($crate::UrlField::Href)))
                call("@url_set_href".to_owned())
                => (format!("url_{op:?} {url}{}", tail(", ", ", ", &args)));
            // Python's `/`, `//` or `%` over two `int`s or two `float`s.
            //
            // A zero divisor raises `ZeroDivisionError`, so the op is fallible
            // unless the frontend proved the divisor is a nonzero constant.
            PythonDivision {
                // Which operator this is.
                op: [$crate::PythonDivisionOp],
                // The dividend.
                lhs: one,
                // The divisor.
                rhs: one,
                // Whether the divisor can be zero at run time.
                divisor_checked: [bool],
            } runs(vec![Runs::converts([lhs, rhs])])
                fallible(*divisor_checked)
                call("@python_division".to_owned())
                => (format!("python_division {lhs} {} {rhs} checked={divisor_checked:?}", op.source_text()));
            // Raise the source language's error unless a binding whose storage
            // can be unassigned (`smelt_mir::LocalInit::MaybeUnbound`) is
            // assigned: a Python name assigned on only some paths, a JavaScript
            // binding read in its temporal dead zone through a closure.
            //
            // MIR lowering's definite-assignment pass is the only producer: it
            // puts one before every read of such a binding that the analysis
            // cannot prove assigned. The check answers nothing; past it the
            // binding is assigned, so the read after it is an ordinary one.
            BindingCheck {
                // The binding, always a place naming the local itself.
                binding: one @READ,
                // The error an unassigned binding raises.
                unbound: [$crate::UnboundRead],
            } changes(nothing)
                fallible(true)
                call(format!("@binding_check_{}", unbound.name()))
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("binding_check {binding} or {}", unbound.name()));
            // A check, before a use of a typed list inside a `try`, that the
            // list holds no value its element cannot: an erased view of it
            // can write one, and the use then throws a `TypeError`.
            //
            // MIR lowering places it (`lower::passes::list_checks`) so that
            // throw has the handler's unwind edge. It answers nothing.
            ListCheck {
                // The list, a place without an index.
                list: one @READ,
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                fallible(true)
                call("@list_check".to_owned())
                => (format!("list_check {list}"));
            // A check, before a write of a member of an erased value inside a
            // `try`, that the value can hold the member: an absent or a
            // primitive one cannot, and the write then throws a `TypeError`.
            //
            // MIR lowering places it (`lower::passes::erased_reads`) so that
            // throw has the handler's unwind edge. It answers nothing.
            PropertyWriteCheck {
                // The erased value written to.
                receiver: one @READ,
                // The member's key.
                key: one @READ,
            } runs(vec![Runs::Names(receiver, key)])
                moves(Some(Moves::new(&[READ, READ], READ)))
                fallible(true)
                call("@property_write_check".to_owned())
                => (format!("property_write_check {receiver}, {key}"));
            // A check, before a statement that reads a property inside a `try`,
            // that the property holds a value of the type it is read at. One a
            // view of the object left with another value throws a `TypeError`.
            //
            // MIR lowering places it (`lower::passes::erased_reads`) where the
            // statement itself cannot have the handler's unwind edge. It answers
            // nothing.
            PropertyReadCheck {
                // The property read.
                read: one @READ,
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                fallible(true)
                call("@property_read_check".to_owned())
                => (format!("property_read_check {read}"));
            // Whether an object holds a property otherwise than in the field its type
            // declares: a view left another value there or deleted it, or the
            // object may be of another type than its handle. Where the answer is
            // `false`, the field's value is what the object holds.
            //
            // MIR passes write it (`lower::passes::kept_reads`) before a use that
            // takes any value.
            PropertyKept {
                // The object, which may be absent: an absent one keeps nothing.
                object: one @READ,
                // The property.
                field: (sym "field"),
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("property_kept {object}, {field}"));
            // What a call answered, at the type the checker claims for it, one that a
            // look at the value decides
            // ([`crate::type_normalize::is_checked_at_once`]). Any other value throws
            // a `TypeError`.
            ClaimedRead {
                // The answer, of no static type.
                value: one @ERASED,
                // The claimed type.
                target: (ty),
                // The message of the `TypeError` where it is `undefined`.
                missing: [Option<String>],
                // Whether it is an operand of `+` between numbers, which converts
                // an absence and a boolean, as JavaScript does.
                adds: [bool],
            } runs(vec![Runs::Extracts(value, *target)])
                fallible(true)
                call("@claimed_read".to_owned())
                => (format!(
                    "claimed_read {value} as {target}{}{}",
                    if *adds { " in +" } else { "" },
                    missing.as_ref().map_or_else(String::new, |text| format!(" else {text}"))
                ));
            // The value an object holds under a property, at a type wider than the
            // property's own. A value that type does not have either throws a
            // `TypeError`.
            //
            // The property is read through an erased view of the object. MIR
            // passes write it (`lower::passes::kept_reads`) where the slot the
            // value goes to is that wide.
            PropertyReadAt {
                // What was read, of no static type.
                read: one @ERASED,
                // The property.
                field: (sym "field"),
                // The type of the slot.
                target: (ty),
            } runs(vec![Runs::Extracts(read, *target)])
                fallible(true)
                call("@property_read_at".to_owned())
                => (format!("property_read_at {field} {read} as {target}"));
            // A check that an erased value has the method an operation stands
            // for: an absent value, and one without it, throw a `TypeError`.
            // It answers nothing.
            //
            // MIR lowering places it before the operation
            // (`ExprKind::MethodReceiver`).
            MethodCheck {
                // The receiver of the call.
                receiver: one @READ,
                // The method's name.
                method: [String],
                // The call's callee, as the `TypeError` names it.
                callee: [String],
            } changes(nothing)
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("method_check {receiver}.{method} ({callee})"));
            // Python's `d[k]` read, which raises `KeyError` on a missing key.
            PythonDictRead {
                // The dictionary.
                dict: one,
                // The key.
                key: one,
            } runs(vec![Runs::compares([key])])
                moves(Some(Moves::new(&[MAP, T], U)))
                fallible(true)
                call("@python_dict_read".to_owned())
                => (format!("python_dict_read {dict}, {key}"));
            // A dynamic Python value (an `Any` or an `object`) read at the
            // declared type of the slot it goes into. A value that type cannot
            // hold raises `TypeError`; nothing is converted silently.
            //
            // The Python frontend puts one wherever a value whose type holds a
            // `PyValue` reaches a slot of another type, so an enclosing `try`
            // sees the error. Where only Rust codegen meets the two types (the
            // adapter of a callback), it makes the same checked read and raises
            // through the panic route.
            PyValueRead {
                // The dynamic value.
                value: one,
                // The slot's type.
                target: (ty),
                // Whether the value may be of another type. One of a type
                // parameter bounded by `int` or `str` is not.
                can_fail: [bool],
            } changes(nothing)
                fallible(*can_fail)
                call("@py_value_read".to_owned())
                => (format!("py_value_read {value} as {target}{}", if *can_fail { "" } else { ", its bound" }));
            // A value of a type parameter where its class or interface bound is
            // wanted (`show(a)` with `a: A`, `A: Animal` and
            // `def show(animal: Animal)`): the same object, held as the bound.
            BoundValue {
                // The value, whose static type is the bounded type parameter.
                value: one,
                // The bound's class or interface.
                bound: (sym "class"),
            } changes(nothing)
                => (format!("bound_value {value} as {bound}"));
            // A Python operator on a dynamic value (see [`crate::PyValueOp`]).
            // An operand of a static type is taken as the dynamic value it is.
            PyValueCall {
                // Which operator this is.
                op: [$crate::PyValueOp],
                // The left operand.
                left: one,
                // The right operand.
                right: one,
            } runs(vec![Runs::Anything])
                fallible(true)
                call(format!("@py_value {}", op.name()))
                => (format!("py_value {left} {} {right}", op.name()));
            // Python's `len(value)` or `abs(value)` of a value that a type
            // parameter or a dynamic slot holds (see
            // [`crate::PyValueMeasure`]).
            PyValueMeasured {
                // What is asked.
                measure: [$crate::PyValueMeasure],
                // The value.
                value: one,
            } runs(vec![Runs::Anything])
                fallible(true)
                call(format!("@py_value {}", measure.name()))
                => (format!("py_value_{} {value}", measure.name()));
            // Python's `receiver.method(args)` on a dynamic value, or the
            // operation a special method stands for: `a[k]` is
            // `__getitem__`. What the value holds answers it, or raises.
            PyValueMethod {
                // The dynamic value.
                receiver: one @READ,
                // The method's name.
                method: [String],
                // The names of the last arguments, given by keyword.
                names: [Vec<String>],
                // The arguments, each a dynamic value.
                args: many,
            } runs(vec![Runs::Anything])
                fallible(true)
                call(format!("@py_value {method}"))
                => (format!("py_value_method {receiver}.{method}({}) {}", args.join(", "), names.join(" ")));
            // Python's `item in value` of a dynamic value.
            PyValueContains {
                // The dynamic value.
                value: one @READ,
                // The item, a dynamic value too.
                item: one @READ,
            } runs(vec![Runs::Anything])
                fallible(true)
                call("@py_value in".to_owned())
                => (format!("py_value_contains {item} in {value}"));
            // The `count` items of a dynamic value, as a tuple: Python's
            // `a, b = value`.
            PyValueUnpack {
                // The dynamic value.
                value: one @READ,
                // How many items there must be.
                count: [usize],
            } runs(vec![Runs::Anything])
                fallible(true)
                call("@py_value unpack".to_owned())
                => (format!("py_value_unpack {value} into {count}"));
            // The iterator of a loop over a dynamic value.
            PyValueIterate {
                // The dynamic value.
                value: one @READ,
            } runs(vec![Runs::Anything])
                fallible(true)
                call("@py_value iter".to_owned())
                => (format!("py_value_iterate {value}"));
            // Python's `type(value).__name__` of a dynamic value: the class of
            // what it holds.
            PyValueTypeName {
                // The dynamic value.
                value: one,
                // Whether it is `__qualname__`, with the classes around a
                // nested one.
                qualified: [bool],
            } changes(nothing)
                => (
                    {
                        let name = if *qualified { "qualname" } else { "name" };
                        format!("py_value_type_{name} {value}")
                    }
                );
            // Python's `isinstance(value, targets)` of a dynamic value: the
            // class of what it holds is one of `targets` or below one.
            PyValueInstance {
                // The dynamic value.
                value: one,
                // The types tested for.
                targets: [Vec<$crate::PyInstanceTarget>],
            } changes(nothing)
                => (format!("py_value_instance {value} of {targets:?}"));
            // Python's `xs[i]` on a list: a negative index counts from the end,
            // and an index out of range raises `IndexError`.
            PythonListRead {
                // The list.
                list: one,
                // The index, an `int`.
                index: one,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST, READ], T)))
                fallible(true)
                call("@python_list_read".to_owned())
                => (format!("python_list_read {list}, {index}"));
            // The `count` items of a list or a generator, as a tuple: Python's
            // `a, b = items`. Raises `ValueError` for any other number of
            // items.
            PythonUnpack {
                // What holds the items.
                items: one,
                // How many there must be.
                count: [usize],
                // Whether the error for too many says how many there are.
                counted: [bool],
            } runs(vec![Runs::Iterates(vec![items])])
                fallible(true)
                call("@python_unpack".to_owned())
                moves(Some(Moves::new(&[LIST], Moved::Each(&T))))
                => (format!("python_unpack {items} into {count}{}", if *counted { " counted" } else { "" }));
            // A Python exception instance: an instance of the class whose own
            // name and bases up to `BaseException` are `classes`, built from
            // the constructor arguments `BaseException.__init__` keeps.
            // The runtime keeps the `str` and the `repr` of each.
            PyExceptionNew {
                // The class's own name first, then each base.
                classes: [Vec<$crate::Symbol>],
                // The constructor arguments.
                args: many,
            } runs(vec![Runs::converts(args)])
                => (format!("py_exception_new {classes:?} [{}]", args.join(", ")));
            // Python's `str(value)` of a value whose Python text the runtime
            // writes: a container, an exception, `None`.
            PyStr {
                // The value.
                value: one,
            } runs(vec![Runs::converts([value])])
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("py_str {value}"));
            // Python's `repr(value)`.
            PyRepr {
                // The value.
                value: one,
            } runs(vec![Runs::converts([value])])
                moves(Some(Moves::new(&[READ], READ)))
                => (format!("py_repr {value}"));
            // Python's `json.dumps(value)` with its default arguments, encoded
            // by the value's static type (`int` and `float` stay distinct).
            PyJsonDumps {
                // The JSON-compatible value.
                value: one @READ,
                // `indent=`: the `str` one nesting level indents by (an
                // `int` indent is already spelled as that many spaces), or
                // none for the one-line form.
                indent: opt @READ,
                // Whether the value may hold one with no JSON form, which
                // raises `TypeError`: a part of no static type.
                refusable: [bool],
            } changes(nothing)
                moves(Some(Moves::new(&[READ, READ], READ)))
                fallible(*refusable)
                call("@py_json_dumps".to_owned())
                => (
                    {
                        let refusable = if *refusable { " (refusable)" } else { "" };
                        let indent = indent.map_or_else(String::new, |text| format!(", indent {text}"));
                        format!("py_json_dumps{refusable} {value}{indent}")
                    }
                );
            // Python's `json.loads(text)` decoded into the expression's own
            // static type (an `int` stays exact at any size); raises
            // `json.JSONDecodeError` on a malformed document.
            PyJsonLoads {
                // The JSON text.
                text: one @READ,
            } runs(vec![Runs::converts([text])])
                fallible(true)
                call("@py_json_loads".to_owned())
                => (format!("py_json_loads {text}"));
            // `e.args`: the constructor arguments of an exception, as the
            // runtime's `SmeltPyExceptionArgs`.
            PyExceptionArgs {
                // The exception.
                exception: one,
            } changes(nothing)
                => (format!("py_exception_args {exception}"));
            // `type(e).__name__` of an exception: the name of the class that was
            // raised, which an `except` clause of several classes does not say.
            PyExceptionTypeName {
                // The exception.
                exception: one,
                // Whether it is `__qualname__`, with the classes around a
                // nested one.
                qualified: [bool],
            } changes(nothing)
                => (
                    {
                        let name = if *qualified { "qualname" } else { "name" };
                        format!("py_exception_type_{name} {exception}")
                    }
                );
            // `type(e)` of an exception: the class that was raised, as the
            // runtime's `SmeltPyExceptionClass`.
            PyExceptionClassOf {
                // The exception.
                exception: one,
            } changes(nothing)
                => (format!("py_exception_class_of {exception}"));
            // An exception class named as a value: `classes` is its own name
            // and then each class above it.
            PyExceptionClassNew {
                // The class and those above it.
                classes: [Vec<$crate::Symbol>],
            } changes(nothing)
                => (format!("py_exception_class_new {classes:?}"));
            // `issubclass(class, C)` of an exception class, `C` one of
            // `classes`.
            PyExceptionClassBelow {
                // The tested class.
                class: one,
                // The classes it may be, or be below.
                classes: [Vec<$crate::Symbol>],
            } changes(nothing)
                => (format!("py_exception_class_below {class}, {classes:?}"));
            // `class.__name__` of an exception class.
            PyExceptionClassName {
                // The class.
                class: one,
            } changes(nothing)
                => (format!("py_exception_class_name {class}"));
            // `e.__context__`: the exception that was being handled when `e`
            // was raised, or `None`.
            PyExceptionContext {
                // The exception.
                exception: one,
            } hidden(exception)
                => (format!("py_exception_context {exception}"));
            // A step in handling `exception`, for `__context__` (see
            // [`crate::PyHandlingStep`]).
            PyExceptionHandling {
                // What is done.
                step: [$crate::PyHandlingStep],
                // The exception.
                exception: one,
            } hidden(exception)
                => (format!("py_exception_handling {step:?} {exception}"));
            // `e.__traceback__` of an exception that was raised.
            PyExceptionTraceback {
                // The exception.
                exception: one,
            } runs(vec![Runs::converts([exception])])
                => (format!("py_exception_traceback {exception}"));
            // Python's `print(...)` with `sep=`, `end=`, `file=` or `flush=`: write
            // `text`, already joined and ended, to standard output (or
            // standard error) as it is, adding no newline.
            PyWrite {
                // The complete text to write.
                text: one @READ,
                // Whether it goes to standard error (`file=sys.stderr`).
                stderr: [bool],
                // Whether it may not wait in the output buffer (`flush=True`).
                flush: [bool],
            } runs(vec![Runs::converts([text])])
                => (format!("py_write {text}, stderr {stderr}, flush {flush}"));
            // `e.value` of a `StopIteration`: its first argument, or `None`,
            // as the runtime's `SmeltPyExceptionArg`.
            PyExceptionValue {
                // The exception.
                exception: one,
            } changes(nothing)
                => (format!("py_exception_value {exception}"));
            // Whether an `except` clause naming `classes` catches `exception`.
            PyExceptionCaughtBy {
                // The caught exception.
                exception: one,
                // The classes the clause names.
                classes: [Vec<$crate::Symbol>],
                // Whether the clause catches an error the runtime raised
                // without a class: true when it names only builtin classes.
                catches_unclassified: [bool],
            } changes(nothing)
                => (format!("py_exception_caught_by {exception}, {classes:?}, {catches_unclassified}"));
            // The `args` `BaseException.__init__(*args)` stores: the runtime's
            // `SmeltPyExceptionArgs` of these values' `str` and `repr`.
            PyExceptionArgsNew {
                // The arguments.
                args: many @READ,
                // Whether `OSError.__init__` takes them, which reads the number,
                // the text and the files of a failed system call in them.
                of_os_error: [bool],
            } runs(vec![Runs::converts(args)])
                => (format!("py_exception_args_new{} [{}]", if *of_os_error { " (OSError)" } else { "" }, args.join(", ")));
            // A new Python `collections` container (`deque`, `Counter`,
            // `defaultdict`, `OrderedDict`): the runtime type's constructor,
            // with the operands [`crate::PyCollectionCtor`] documents.
            PyCollectionNew {
                // Which container, built from what.
                ctor: [$crate::PyCollectionCtor],
                // The constructor's operands.
                args: many,
            } runs(vec![Runs::Anything])
                fresh(false)
                fallible(ctor.fallible())
                call(format!("@py_collection_new_{ctor}"))
                => (format!("py_collection_new {ctor} [{}]", args.join(", ")));
            // One method of a Python `collections` container. The container is a
            // shared handle, so a method that changes it does so behind the
            // handle: the receiver is never written in place.
            PyCollectionOp {
                // The runtime method.
                method: [$crate::PyCollectionMethod],
                // The container.
                receiver: one,
                // The method's operands, as [`crate::PyCollectionMethod`]
                // documents them.
                args: many,
            }
                updates_state(receiver)
                runs(vec![if method.has_effect() { Runs::Anything } else { Runs::compares([receiver].into_iter().chain(args)) }])
                fallible(method.fallible())
                call(format!("@py_collection_{method}"))
                => (format!("py_collection_{method} {receiver}{}", tail(", ", ", ", &args)));
            // A function of Python's standard library, by its row in
            // `smelt_stdlib::py_library`.
            PyLibraryCall {
                // The function.
                function: [$crate::PyLibraryFunction],
                // One operand for each parameter the runtime's function takes,
                // the receiver first. What a `*args` takes comes last.
                args: many,
            }
                runs(if function.has_effect() { vec![Runs::Anything] } else { Vec::new() })
                fallible(function.raises())
                call(format!("@{}", function.row().name))
                => (format!("py_library_call {} [{}]", function.row().name, args.join(", ")));
            // A Python `bytes` as the program writes it (`b"\x00a"`).
            PyBytesLiteral {
                // The bytes.
                bytes: [Vec<u8>],
            } changes(nothing)
                => (format!("py_bytes {bytes:?}"));
            // One step of a Python call whose argument count only the run
            // tells (`f(*xs, **extra)`): a check, which answers nothing or
            // raises `CPython`'s `TypeError`, or the call of a function value.
            PyCallBinding {
                // The check.
                step: [$crate::PyCallStep],
                // The operands [`crate::PyCallStep`] documents.
                args: many @READ,
            }
                runs(vec![Runs::Anything])
                fallible(step.is_fallible())
                call(format!("@py_call_{}", step.text()))
                => (format!("py_call_binding {} [{}]", step.text(), args.join(", ")));
            // The exception a `raise` of an instance of a user exception class
            // raises: the runtime's `SmeltPyException` carrying the instance.
            PyExceptionFromInstance {
                // The instance, of a class with `ClassProtocol::PyException`.
                instance: one,
            } changes(nothing)
                => (format!("py_exception_from_instance {instance}"));
            // The instance of the user exception class `class` that a caught
            // exception carries, which an `except class as e` clause binds after
            // its class test matched.
            PyExceptionInstance {
                // The caught exception.
                exception: one @READ,
                // The class the clause binds the instance as.
                class: (sym "class"),
            } changes(nothing)
                => (format!("py_exception_instance {exception} as {class}"));
            // `BaseException.__str__` (`repr` false) or `BaseException.__repr__`
            // of an instance of a user exception class: the text of its `args`,
            // and for `repr` its runtime class's name.
            PyExceptionDefaultText {
                // The instance.
                instance: one @READ,
                // Whether this is `__repr__`.
                repr: [bool],
            } runs(vec![Runs::converts([instance])])
                => (format!("py_exception_default_text {instance}, repr {repr}"));
            // Python's `xs[i]` read of a `list` or `str`: a negative index
            // counts from the end, and one past either end raises
            // `IndexError`.
            PythonSequenceRead {
                // The list or string.
                sequence: one,
                // The `int` index.
                index: one,
            } changes(nothing)
                fallible(true)
                call("@python_sequence_read".to_owned())
                moves(Some(Moves::new(&[SEEN_LIST, READ], T)))
                => (format!("python_sequence_read {sequence}, {index}"));
            // Python's `min(iterable)` / `max(iterable)` over a list (a set or
            // other iterable is projected to one first): the FIRST item no
            // other item is less (greater) than by `<` (`>`), exactly the
            // comparisons `CPython` makes, and `ValueError` on an empty list.
            // With `key=`, the key runs once per item in list order and the
            // items' keys are compared instead.
            PythonListExtrema {
                // Which extremum.
                op: [$crate::NumericExtremaOp],
                // The list of comparable items.
                list: one,
                // Optional key closure for `min(values, key=...)`: maps one
                // item to the comparable value.
                key: opt @CALLED,
            } runs(vec![Runs::calls(key), Runs::compares([list])])
                moves(Some(Moves::new(&[LIST, KEY], T)))
                fallible(true)
                call("@python_list_extrema".to_owned())
                => (
                    {
                        let key_text = if key.is_some() { " <key>" } else { "" };
                        format!("python_list_{op} {list}{key_text}")
                    }
                );
            // The position that Python's `xs[i] = v` stores at: `i`, counted from
            // the end when negative, or `IndexError("list assignment index out
            // of range")` where the list has no such item.
            PyListStoreAt {
                // The list stored into.
                list: one @READ,
                // The position, a machine integer.
                index: one,
            } changes(nothing)
                moves(Some(Moves::new(&[READ, READ], READ)))
                fallible(true)
                call("@py_list_store_at".to_owned())
                => (format!("py_list_store_at {list}, {index}"));
            // Python's `sorted(iterable)` where the values compared answer `<`
            // themselves: values of a type parameter, or instances of a class
            // with `__lt__`. A new list; what the comparison raises, it raises.
            PySorted {
                // The list to copy and sort.
                list: one @RECV,
                // Optional key closure: maps one item to the value compared.
                key: opt @CALLED,
                // Whether to sort in descending order.
                reverse: [bool],
            } runs(vec![Runs::calls(key), Runs::compares([list])])
                moves(key.is_some().then_some(Moves::new(&[LIST, KEY], LIST)))
                fallible(true)
                call("@py_sorted".to_owned())
                fresh(true)
                => (
                    {
                        let key_text = if key.is_some() { " <key>" } else { "" };
                        let reverse_text = if *reverse { " reverse" } else { "" };
                        format!("py_sorted {list}{key_text}{reverse_text}")
                    }
                );
            // Python's `min(iterable)` / `max(iterable)` where the values
            // compared answer `<` and `>` themselves (see `PySorted`).
            PyExtremum {
                // Which extremum.
                op: [$crate::NumericExtremaOp],
                // The list of items.
                list: one,
                // Optional key closure: maps one item to the value compared.
                key: opt @CALLED,
            } runs(vec![Runs::calls(key), Runs::compares([list])])
                moves(key.is_some().then_some(Moves::new(&[LIST, KEY], T)))
                fallible(true)
                call("@py_extremum".to_owned())
                => (
                    {
                        let key_text = if key.is_some() { " <key>" } else { "" };
                        format!("py_{op} {list}{key_text}")
                    }
                );
            // Python's `xs[start:end:step]` on a `list` or `str` with an explicit
            // step: the positions `slice.indices` picks, in step order. A zero
            // step raises `ValueError`.
            PythonStepSlice {
                // The list or string.
                sequence: one,
                // Optional start bound.
                start: opt,
                // Optional end bound.
                end: opt,
                // The step.
                step: one,
            } changes(nothing)
                moves(Some(Moves::new(&[LIST, READ, READ, READ], LIST)))
                fallible(true)
                call("@python_step_slice".to_owned())
                => (format!("python_step_slice {sequence}, {}, {}, {step}", opt(&start), opt(&end)));
            // `btoa` / `atob`: the base64 transcoders of the web platform.
            //
            // Fallible in both directions: `btoa` refuses a code point above U+00FF
            // and `atob` refuses malformed base64, so both throw a catchable
            // `InvalidCharacterError` `DOMException`.
            Base64Transcode {
                // Which direction this is.
                op: [$crate::Base64Op],
                // The string transcoded.
                operand: one,
            } runs(vec![Runs::converts([operand])])
                fallible(true)
                call(format!("@{}", op.name()))
                => (format!("{} {operand}", op.name()));
            // `new RegExp(pattern, flags)` over a pattern that is NOT a source literal.
            //
            // A literal pattern (`/a+/`, `new RegExp('a+')`) is checked by the
            // frontend and stays an ordinary `New { class: RegExp }`. A pattern that is
            // only known at run time can be malformed, and JavaScript answers that
            // with a catchable `SyntaxError` AT CONSTRUCTION (`try { new RegExp(p) }
            // catch { .. }`), so this operation is fallible rather than an infallible
            // rvalue that could only panic at the first match.
            RegExpCompile {
                // The pattern text, a `String`.
                pattern: one,
                // The flags text, a `String` (`""` when the source passed none).
                flags: one,
            } runs(vec![Runs::converts([pattern, flags])])
                fallible(true)
                call("@regexp_compile".to_owned())
                => (format!("regexp_compile {pattern} {flags}"));
            // A `DataView` element accessor: `getInt16(offset, littleEndian?)` or
            // `setFloat64(offset, value, littleEndian?)`, which throws a catchable
            // `RangeError` when the offset is outside the view.
            //
            // One node for all twenty accessors, carrying the DIRECTION and the
            // element type the registry resolved from the source member name. The
            // element kind is not a property of the receiver here (the same view
            // answers `getInt16` and `getFloat64`), which is why `DataView` cannot
            // share `ByteArrayOp`'s shape, where the kind rides on the value.
            DataViewAccess {
                // Whether this accessor WRITES (`setX`) rather than reads (`getX`).
                write: [bool],
                // The element type, which is the accessor's width and signedness.
                element: [$crate::TypedArrayElement],
                // The `DataView` receiver.
                view: one,
                // The accessor arguments, as written.
                args: many,
            } stores(*write)
                runs(vec![Runs::converts(args)])
                fallible(true)
                call(format!(
                    "@data_view_{}{}",
                    if *write { "set" } else { "get" },
                    element.element_name()
                ))
                => (format!(
                    "data_view_{}{} {view} {}",
                    if *write { "set" } else { "get" },
                    element.element_name(),
                    args.join(" ")
                ));
            // A fallible JavaScript `bigint` operation (see [`crate::BigIntOp`]):
            // `BigInt(x)`, `BigInt.asIntN`/`asUintN`, and the bigint `/`, `%` and
            // `**`, each of which can throw a catchable `RangeError`.
            BigIntCall {
                // Which operation this is.
                op: [$crate::BigIntOp],
                // The operands in source order (`[value]`, `[bits, value]`, or
                // `[lhs, rhs]`).
                args: many,
            } runs(vec![Runs::converts(args)])
                fallible(true)
                call(format!("@{}", op.name()))
                => (format!("{} {}", op.name(), args.join(" ")));
            // A Python `str` method with `CPython`'s own rules (see
            // [`crate::PyStrOp`]); the ones that can raise take an unwind edge.
            PyStrCall {
                // Which method this is.
                op: [$crate::PyStrOp],
                // The receiver, then the method's operands.
                args: many,
            } runs(vec![Runs::converts(args)])
                fallible(op.can_raise())
                call(format!("@py_str_{}", op.name()))
                => (format!("py_str_{} {}", op.name(), args.join(" ")));
            // A raising Python numeric operation (see [`crate::PyNumericOp`]):
            // `int(s)`, `int(x)` of a float, `float(n)`, `/`, `//`, `%`, `**`,
            // the shifts, and the conversion to an index or a size.
            PyNumericCall {
                // Which operation this is.
                op: [$crate::PyNumericOp],
                // The operands in source order.
                args: many,
            } runs(vec![Runs::converts(args)])
                fallible(op.can_raise())
                call(format!("@{}", op.name()))
                => (format!("{} {}", op.name(), args.join(" ")));
            // `new URL(input, base?)`: a parsed WHATWG URL value, which throws a
            // catchable `TypeError` when the input (resolved against the base) is not
            // a valid URL.
            //
            // Both operands are strings; a `URL` argument is read as its `href` by
            // the frontend, the stringification the constructor itself performs.
            UrlNew {
                // The URL text to parse.
                input: one,
                // The base URL text a relative `input` resolves against.
                base: opt,
            } runs(vec![Runs::converts([input].into_iter().chain(base))])
                fallible(true)
                call("@url_new".to_owned())
                => (base.map_or_else(
                    || format!("url_new {input}"),
                    |base| format!("url_new {input}, {base}"),
                ));
            // `JSON.parse(text)` / Python `json.loads(text)`, which throws a catchable
            // `SyntaxError` on malformed text.
            //
            // `target` is `Some(T)` when the SOURCE declared the parse's type:
            // `JSON.parse<T>(s)`, `JSON.parse(s) as T`, or a parse that flows straight
            // into a `T`-annotated variable, `T`-typed parameter or `T`-returning
            // function. Such a parse is a typed entry boundary: the backend decodes
            // the parsed value strictly into `T` and throws a catchable `TypeError` on
            // mismatch (design adapted from Bun's `--aot` typed entry checks,
            // oven-sh/bun#45631). `None` keeps the dynamic parse whose type is the
            // frontend's fallback (an untyped `JSON.parse(s)`, Python `json.loads`).
            JsonParse {
                // The JSON text.
                text: one,
                // The source-declared type the parsed value is decoded into.
                target: [Option<$crate::TypeId>],
            } runs(vec![Runs::converts([text])])
                fallible(true)
                call(if target.is_some() { "@json_decode" } else { "@json_parse" }.to_owned())
                => (format!(
                    "{} {text}",
                    if target.is_some() { "json_decode" } else { "json_parse" }
                ));
        }
    };
}

/// The operations MIR lowering handles by hand, because they carry a mutation
/// receiver or short-circuiting control flow.
#[macro_export]
#[doc(hidden)]
macro_rules! op_group_custom {
    ($callback:path; $($before:tt)*) => {
        $callback! {
            $($before)*
            // Call a closure value.
            ClosureCall {
                // Closure value to call.
                callee: one @CALLED,
                // Call arguments.
                args: many @CALLED,
            }
                runs(vec![Runs::Invokes(callee, Some(args))])
                => (format!("closure_call {callee}({})", args.join(", ")));
            // `f.call(thisArg, ..args)` / `f.apply(thisArg, argsArray)` on an
            // erased `f`, resolved at run time as JavaScript resolves it: a
            // function (or callable object) runs with `thisArg` as its `this`,
            // and an object with its own `call`/`apply` member runs that member
            // with the object as `this`. One operation, because the method read
            // is not a value the source can observe.
            ErasedFunctionMethodCall {
                // The erased value the method is called on.
                receiver: one @CALLED,
                // `call` or `apply`.
                method: (sym "method"),
                // The source arguments, `thisArg` first.
                args: many @CALLED,
            }
                runs(vec![Runs::calls([receiver].into_iter().chain(args))])
                => (format!("{receiver}.{method}!({})", args.join(", ")));
            // Call a method through a TypeScript optional-chain receiver.
            OptionalMethod {
                // Receiver operand, either `T` or `Option<T>`.
                receiver: one @CALLED,
                // Method name to call when the receiver is present.
                method: (sym "method"),
                // The method's own type arguments.
                type_args: [$crate::TypeArguments],
                // Call arguments.
                args: many @CALLED,
            }
                runs(vec![Runs::Anything])
                => (format!("{receiver}?.{method}{type_args}({})", args.join(", ")));
            // Return an optional value's content or a fallback operand.
            OptionalCoalesce {
                // Optional operand to inspect.
                optional: one @ALIAS,
                // Fallback operand used when the optional is empty.
                fallback: one @ALIAS,
            } changes(nothing)
                moves(Some(Moves::new(&[T, T], T)))
                // Both arms may become the result.
                => (format!("{optional} ?? {fallback}"));
            // Return an optional value, or a fallback when it is `undefined`:
            // a parameter default, which keeps a `null`.
            OptionalDefault {
                // Optional operand to inspect.
                optional: one @ALIAS,
                // Fallback operand used when the optional is `undefined`.
                fallback: one @ALIAS,
            } changes(nothing)
                moves(Some(Moves::new(&[T, T], T)))
                // Both arms may become the result.
                => (format!("{optional} default {fallback}"));
            // Push one item into a list and return the new length.
            ListPush {
                // List value to mutate.
                list: one @RECV_MUT,
                // Item to append.
                item: one @STORED,
            }
                moves(Some(Moves::new(&[LIST, T], READ)))
                mutates(Some(list))
                => (format!("list_push {list}, {item}"));
            // Extend a list with items from another list and return `None`.
            ListExtend {
                // List value to mutate.
                list: one @RECV_MUT,
                // List supplying items to copy.
                other: one @READ,
            }
                moves(Some(Moves::new(&[LIST, LIST], READ)))
                // `extend` copies `other`'s elements out; `other` keeps its buffer.
                mutates(Some(list))
                runs(vec![Runs::Iterates(vec![other])])
                => (format!("list_extend {list}, {other}"));
            // Insert one item into a list at an integer index and return `None`.
            ListInsert {
                // List value to mutate.
                list: one @RECV_MUT,
                // Integer index where the item is inserted.
                index: one @READ,
                // Item to insert.
                item: one @STORED,
            }
                moves(Some(Moves::new(&[LIST, READ, T], READ)))
                mutates(Some(list))
                => (format!("list_insert {list}, {index}, {item}"));
            // Insert zero or more items at the front of a list and return the new length.
            ListUnshift {
                // List value to mutate.
                list: one @RECV_MUT,
                // Items to insert at the front.
                items: splice @STORED,
            }
                moves(Some(Moves::new(&[LIST, T], READ)))
                mutates(Some(list))
                => (format!("list_unshift {list} [{}]", items.join(", ")));
            // Reverse a list in place and return the language-specific result.
            ListReverse {
                // List value to mutate.
                list: one @ALIAS_MUT,
            }
                moves(Some(Moves::new(&[LIST], LIST)))
                mutates(Some(list))
                => (format!("list_reverse {list}"));
            // Fill a list range with one value.
            ListFill {
                // List value to mutate.
                list: one @ALIAS_MUT,
                // Value to assign.
                value: one @STORED,
                // Inclusive start index, or omitted for zero.
                start: opt,
                // Exclusive end index, or omitted for collection length.
                end: opt,
            }
                moves(Some(Moves::new(&[LIST, T, READ, READ], LIST)))
                mutates(Some(list))
                => (format!("list_fill {}, {}, {}, {}", list, value, opt(&start), opt(&end)));
            // Copy a range inside a list.
            ListCopyWithin {
                // List value to mutate.
                list: one @ALIAS_MUT,
                // Target index.
                target: one,
                // Source start index.
                start: one,
                // Source end index, or omitted for collection length.
                end: opt,
            }
                moves(Some(Moves::new(&[LIST, READ, READ, READ], LIST)))
                mutates(Some(list))
                => (format!("list_copy_within {}, {}, {}, {}", list, target, start, opt(&end)));
            // Python's `del xs[start:end:step]`: removes, in place, the items
            // at the positions `CPython`'s `slice.indices` picks (out-of-range
            // bounds clamp, a zero step is a `ValueError`).
            PythonSliceDelete {
                // List to mutate.
                list: one @RECV_MUT,
                // Optional start bound.
                start: opt,
                // Optional end bound.
                end: opt,
                // Optional step.
                step: opt,
            }
                moves(Some(Moves::new(&[LIST, READ, READ, READ], READ)))
                mutates(Some(list))
                fallible(true)
                call("@python_slice_delete".to_owned())
                => (format!("python_slice_delete {list}, {}, {}, {}", opt(&start), opt(&end), opt(&step)));
            // Python's `xs[start:end:step] = items`: without a step (or a step
            // of 1) the slice `CPython`'s `slice.indices` picks is replaced by
            // `items`, which may resize the list; with another step each
            // picked position takes one item, and a length mismatch is a
            // `ValueError` (as is a zero step).
            PythonSliceAssign {
                // List to mutate.
                list: one @RECV_MUT,
                // Optional start bound.
                start: opt,
                // Optional end bound.
                end: opt,
                // Optional step.
                step: opt,
                // The replacement items (a list, evaluated before the target).
                items: one,
            }
                moves(Some(Moves::new(&[LIST, READ, READ, READ, LIST], READ)))
                mutates(Some(list))
                fallible(true)
                call("@python_slice_assign".to_owned())
                => (format!("python_slice_assign {list}, {}, {}, {}, {items}", opt(&start), opt(&end), opt(&step)));
            // Clear all items from a list and return `None`.
            ListClear {
                // List value to mutate.
                list: one @RECV_MUT,
            }
                moves(Some(Moves::new(&[READ], READ)))
                mutates(Some(list))
                => (format!("list_clear {list}"));
            // Remove the first list item equal to a target item and return `None`.
            ListRemove {
                // List value to mutate.
                list: one @RECV_MUT,
                // Item to remove.
                item: one @READ,
            }
                moves(Some(Moves::new(&[LIST, T], READ)))
                mutates(Some(list))
                runs(vec![Runs::compares([list])])
                fallible(true)
                call("@list_remove".to_owned())
                => (format!("list_remove {list}, {item}"));
            // Python's `list.sort()` where the values compared answer `<`
            // themselves (see `PySorted`). What the comparison raises, it
            // raises, with the items in the order they had reached.
            PyListSort {
                // The list to sort.
                list: one @RECV_MUT,
                // Optional key closure: maps one item to the value compared.
                key: opt @CALLED,
                // Whether to sort in descending order.
                reverse: [bool],
            }
                moves(key.is_some().then_some(Moves::new(&[LIST, KEY], READ)))
                mutates(Some(list))
                runs(vec![Runs::calls(key), Runs::compares([list])])
                fallible(true)
                call("@py_list_sort".to_owned())
                => (
                    {
                        let key_text = if key.is_some() { " <key>" } else { "" };
                        let reverse_text = if *reverse { " reverse" } else { "" };
                        format!("py_list_sort {list}{key_text}{reverse_text}")
                    }
                );
            // Sort a list in place and return `None`.
            ListSort {
                // List value to mutate.
                list: one @ALIAS_MUT,
                // Optional comparator closure for JavaScript `Array.prototype.sort`.
                //
                // Like other callbacks, the comparator is a normal closure body
                // referenced by `ExprId`; it takes two list items and returns a number.
                comparator: opt @CALLED,
                // Optional key closure for Python `list.sort(key=...)`.
                //
                // The key is a normal closure body referenced by `ExprId`; it maps one
                // list item to a sortable value. It is mutually exclusive with the
                // JavaScript-style `comparator`.
                key: opt @CALLED,
                // Whether to sort in descending order, as in Python `reverse=True`.
                reverse: [bool],
            }
                moves(Some(Moves::new(&[LIST, Moved::Function(&[T, T], &READ), KEY], LIST)))
                mutates(Some(list))
                runs(vec![Runs::calls(comparator.iter().chain(key)), Runs::compares([list]), Runs::converts((comparator.is_none() && key.is_none()).then_some(list))])
                => (
                    {
                        let comparator_text = if comparator.is_some() {
                            " <comparator>"
                        } else {
                            ""
                        };
                        let key_text = if key.is_some() { " <key>" } else { "" };
                        let reverse_text = if *reverse { " reverse" } else { "" };
                        format!("list_sort {list}{comparator_text}{key_text}{reverse_text}")
                    }
                );
            // Pop the last item from a list. An empty list follows the source
            // language's own rule: JavaScript answers `undefined`, Python
            // raises `IndexError`.
            ListPop {
                // List value to mutate.
                list: one @RECV_MUT,
                // Whether an empty list raises instead of answering a missing value.
                raises_when_empty: [bool],
            }
                moves(Some(Moves::new(&[LIST], T)))
                mutates(Some(list))
                fallible(*raises_when_empty)
                => (format!("list_pop {list}{}", if *raises_when_empty { " raises" } else { "" }));
            // Python's `format(value, spec)` (an f-string's `{value:spec}`) over an
            // `int`, a `float`, a `str` or a dynamic value, with `CPython`'s
            // format-spec mini-language; a spec the type does not take is a `ValueError`.
            PyFormat {
                // The formatted value.
                value: one,
                // The format spec text.
                spec: [String],
            } runs(vec![Runs::converts([value])])
                fallible(true)
                call("@py_format".to_owned())
                => (format!("py_format {value}, {spec:?}"));
            // [`PyFormat`](Self::PyFormat) with a spec built at run time (an
            // f-string's `{value:{width}.{precision}f}`): the value is
            // evaluated first, then the spec's nested replacement fields.
            PyFormatDynamic {
                // The formatted value.
                value: one,
                // The format spec text, a `str`.
                spec: one @READ,
            } runs(vec![Runs::converts([value])])
                fallible(true)
                call("@py_format".to_owned())
                => (format!("py_format_dynamic {value}, {spec}"));
            // Python's `xs.pop(i)`: remove and return the item at `i` (negative
            // from the end); an empty list or an `i` out of range raises
            // `IndexError`.
            PyListPopAt {
                // List value to mutate.
                list: one @RECV_MUT,
                // The position, a machine integer.
                index: one,
            }
                moves(Some(Moves::new(&[LIST, READ], T)))
                mutates(Some(list))
                fallible(true)
                call("@py_list_pop_at".to_owned())
                => (format!("py_list_pop_at {list}, {index}"));
            // Python's `del xs[i]`: remove the item at `i` (negative from the
            // end); an `i` out of range raises `IndexError("list assignment
            // index out of range")`.
            PyListDeleteAt {
                // List value to mutate.
                list: one @RECV_MUT,
                // The position, a machine integer.
                index: one,
            }
                moves(Some(Moves::new(&[READ, READ], READ)))
                mutates(Some(list))
                fallible(true)
                call("@py_list_delete_at".to_owned())
                => (format!("py_list_delete_at {list}, {index}"));
            // Remove and return the first item from a list.
            ListShift {
                // List value to mutate.
                list: one @RECV_MUT,
            }
                moves(Some(Moves::new(&[LIST], T)))
                mutates(Some(list))
                => (format!("list_shift {list}"));
        }
    };
}

/// `items` joined by `separator` after `lead`, or nothing when `items` is empty:
/// the optional argument tail of a `dump` line.
#[must_use]
pub fn tail(lead: &str, separator: &str, items: &[String]) -> String {
    if items.is_empty() {
        String::new()
    } else {
        format!("{lead}{}", items.join(separator))
    }
}

/// An absent optional child's text is `_`.
#[must_use]
pub fn opt(child: &Option<String>) -> String {
    child.clone().unwrap_or_else(|| "_".to_owned())
}

#[cfg(test)]
mod tests {
    //! The text helpers every display clause leans on.

    use super::{opt, tail};

    #[test]
    fn tail_is_nothing_for_no_items_and_leads_otherwise() {
        assert_eq!(tail(", ", ", ", &[]), "");
        let items = ["a".to_owned(), "b".to_owned()];
        assert_eq!(tail(" ", ", ", &items), " a, b");
    }

    #[test]
    fn an_absent_child_prints_as_a_blank() {
        assert_eq!(opt(&None), "_");
        assert_eq!(opt(&Some("x".to_owned())), "x");
    }
}
