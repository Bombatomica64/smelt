//! Type reference resolution: a `TSTypeReference` name (local, imported,
//! qualified, renamed, or a global lib type) resolved to its HIR type, and the
//! checks for names a source module declares or shadows.

use crate::SmeltError;
use crate::context::QualifiedExport;
use crate::lowering::checker_types::iterator_shape::returned_expression_spans;
use crate::lowering::resolve::TypeBinding;
use crate::lowering::{ModuleBuilder, SHARED_TUPLE, TypeOrigin};
use oxc::ast::ast::TSTypeName;
use smelt_hir::{ErasureReason, Item, Step, Type};
use std::collections::HashMap;

impl ModuleBuilder<'_> {
    /// The return type a function declares with `annotation`.
    ///
    /// A generator function's value is always a generator object, so when it
    /// declares one of the interfaces a generator implements (`Iterator<T>`,
    /// `IterableIterator<T>`, `Iterable<T>`, `Generator<T>`, and their async
    /// forms) its return type is the generator yielding `T`, with the
    /// interface's `TReturn` and `TNext` when it names them. `Iterator<T>` in
    /// any other position stays the interface it is, since an ordinary
    /// object can implement it.
    pub(in crate::lowering) fn function_return_annotation_type(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        annotation: &oxc::ast::ast::TSType<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        if function.generator
            && let oxc::ast::ast::TSType::TSTypeReference(reference) = annotation
            && let TSTypeName::IdentifierReference(name) = &reference.type_name
            && matches!(
                name.name.as_str(),
                "Iterator"
                    | "IterableIterator"
                    | "Iterable"
                    | "Generator"
                    | "AsyncIterator"
                    | "AsyncIterableIterator"
                    | "AsyncIterable"
                    | "AsyncGenerator"
            )
            && matches!(self.resolve_type_name(name.name.as_str()), TypeBinding::Lib)
        {
            let args: Vec<&oxc::ast::ast::TSType<'_>> = reference
                .type_arguments
                .as_ref()
                .map_or_default(|args| args.params.iter().collect());
            let yield_ty = match args.first() {
                Some(yielded) => self.ts_type_to_hir(yielded)?,
                None => self.erase(ErasureReason::UnfilledGeneric),
            };
            let return_ty = match args.get(1) {
                Some(returned) => self.ts_type_to_hir(returned)?,
                None => self.ctx.krate.types.intern(Type::UNDEFINED),
            };
            // An iterator interface's open `TNext` is `undefined`, as the
            // same annotation gives any other function (so the generator
            // flows into an `Iterator<T>` slot as the type it has there);
            // `Generator<T>`'s stays the erased resume channel.
            let next_ty = match args.get(2) {
                Some(resumed) => self.ts_type_to_hir(resumed)?,
                None if matches!(
                    name.name.as_str(),
                    "Iterator" | "IterableIterator" | "Iterable"
                ) =>
                {
                    self.ctx.krate.types.intern(Type::UNDEFINED)
                }
                None => self.erase(ErasureReason::UnfilledGeneric),
            };
            return Ok(self.ctx.krate.types.intern(Type::Generator {
                is_async: function.r#async,
                yield_ty,
                return_ty,
                next_ty,
            }));
        }
        let annotated =
            self.body_answer_type(annotation, || returned_expression_spans(function))?;
        Ok(self.open_step_return_type(function, annotation, annotated))
    }

    /// Whether any class, interface or type alias of the crate is named
    /// `name_text`.
    pub(super) fn declared_type_name_exists(&mut self, name_text: &str) -> bool {
        let symbol = self.intern_type_name(name_text);
        self.ctx.declares_type_named(symbol)
    }

    /// Convert type reference to HIR type.
    pub(in crate::lowering) fn type_reference_to_hir(
        &mut self,
        reference: &oxc::ast::ast::TSTypeReference<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        // Bun's `int32` nested in another type is a `number`; the whole-type
        // position never reaches here (`ts_type_to_hir` answers it first).
        if self.is_bun_int32_reference(reference) {
            return Ok(self.ctx.krate.types.intern(Type::Float));
        }
        let name_text = match &reference.type_name {
            TSTypeName::IdentifierReference(name) => name.name.to_string(),
            TSTypeName::QualifiedName(qualified) => Self::qualified_type_name_text(qualified),
            TSTypeName::ThisExpression(_) => {
                return Err(SmeltError::unsupported(
                    self.span(reference.span.start, reference.span.end),
                    "unsupported type reference name",
                ));
            }
        };
        if name_text == SHARED_TUPLE
            && self.type_origin == TypeOrigin::Respelled
            && let Some([oxc::ast::ast::TSType::TSTupleType(tuple)]) = reference
                .type_arguments
                .as_ref()
                .map(|arguments| arguments.params.as_slice())
        {
            return self.tuple_as_list_type(tuple);
        }
        // One resolver decides what the name is: a type parameter in scope
        // first, then a declaration or import of this module, then the lib.
        // Only an unqualified identifier can name a type parameter or shadow
        // the lib (a qualified `NS.Set` never reaches the lib table's
        // spellings).
        let binding = match &reference.type_name {
            TSTypeName::IdentifierReference(_) => self.resolve_type_name(&name_text),
            _ => self
                .types
                .param_type(&name_text)
                .map_or(TypeBinding::Source, TypeBinding::Param),
        };
        if let TypeBinding::Param(param_ty) = binding {
            if reference.type_arguments.is_some() {
                return Err(SmeltError::unsupported(
                    self.span(reference.span.start, reference.span.end),
                    "type parameters cannot be used with type arguments",
                ));
            }
            return Ok(param_ty);
        }
        let args = reference
            .type_arguments
            .as_ref()
            .map_or_default(|args| args.params.iter().collect::<Vec<_>>());
        // An ambient fetch init dictionary becomes a real interface, so a
        // parameter typed by one is a generated struct rather than an erased
        // record. Asked before the table below because it declines for a name
        // the source declares itself, which the table cannot express.
        if let Some(init_ty) = self.ambient_init_interface_type(&name_text)
            && args.is_empty()
        {
            return Ok(init_ty);
        }
        // The table below lowers the GLOBAL lib types by spelling. A name the
        // module declares itself shadows the global one, so it skips the table
        // and resolves through the declaration path in the fallback arm; an
        // empty spelling matches no builtin arm.
        let builtin_spelling = if binding == TypeBinding::Lib {
            name_text.as_str()
        } else {
            ""
        };
        // `Omit` with a fixed key set over a known record. Anything else keeps
        // the opaque reference below, whose `T` a call site still instantiates.
        // `builtin_spelling` is only `Omit` when the resolver answered
        // `TypeBinding::Lib`, so a source `Omit` never reaches here.
        if let ("Omit", [base, keys]) = (builtin_spelling, args.as_slice())
            && let Some(removed) = self.literal_record_keys(keys)
        {
            let lowered = self.ts_type_to_hir(base)?;
            let span = self.span(reference.span.start, reference.span.end);
            if let Some(omitted) = self.omitted_record_type(lowered, &removed, span)? {
                return Ok(omitted);
            }
        }
        match (builtin_spelling, args.as_slice()) {
            ("RegExp", []) => Ok(self.regexp_type()),
            // `Object` asks for what every object has from its prototype, and a
            // primitive is one where a member of it is read.
            ("Object", []) => Ok(self.erase(ErasureReason::OpenLayout)),
            // The lib's `type PropertyKey = string | number | symbol`: a VALUE
            // of this type keeps its kind (`typeof` still tells a number from a
            // string), so it is the union of the three, not the converted key a
            // record stores (`Type::PropKey`). A source declaration of the name
            // never reaches here (`builtin_spelling` is empty for it).
            ("PropertyKey", []) => Ok(self.property_key_value_type()),
            // `BodyInit` is a UNION, not an opaque class. Leaving it opaque made
            // `JSON.stringify(body)` report "value must be JSON-serializable
            // (got Class `BodyInit`)" for a value that is a `string` on every
            // path a program actually takes, and it hid the string arm from body
            // construction. The arms are the spec's, in the spec's order; the
            // ones Smelt does not model yet are their host classes, which is
            // what makes them erase honestly rather than disappear.
            // `ArrayBufferView` is the spec's name for "one of the byte
            // views", and Smelt models each of those concretely (its own host
            // identity, element type and marker; see
            // `smelt_stdlib::host_object`). So the reference is a UNION of
            // them, exactly as `BodyInit` below is a union of its arms — not an
            // opaque nominal class, which erases and, as an erased union
            // member, made every union containing it non-concrete. Hono's
            // `crypto.ts` hands `JSON.stringify` a
            // `string | boolean | number | JSONValue | ArrayBufferView | ArrayBuffer`,
            // and this arm is what makes that union serializable: a view
            // serializes as its element indices, byte storage as `{}`, which is
            // what JavaScript does.
            //
            // A source declaration of the name wins, the same way the ambient
            // init dictionaries defer to one.
            ("ArrayBufferView", []) if !self.source_declares_type("ArrayBufferView") => {
                let mut members = Vec::new();
                for view in smelt_stdlib::TYPED_ARRAY_CLASS_NAMES
                    .iter()
                    .copied()
                    .chain(["DataView"])
                {
                    let name = self.intern_type_name(view);
                    members.push(self.ctx.krate.types.intern(Type::Class {
                        name,
                        args: Vec::new(),
                    }));
                }
                Ok(self.ctx.krate.types.intern(Type::Union(members)))
            }
            // `FormDataEntryValue` is the spec's `File | string` alias, the
            // type of every `FormData` value. Left opaque it was an erased
            // nominal class, and injecting one into a `(string | File)[]`
            // picked the `File` arm for what is a `string` on most paths
            // (Hono's `handleParsingAllValues` pushed `'bbb'` as a `File`).
            // Same rule as `ArrayBufferView` above: a lib alias is its union,
            // and a source declaration of the name wins.
            ("FormDataEntryValue", []) if !self.source_declares_type("FormDataEntryValue") => {
                let file_name = self.intern_type_name("File");
                let file_ty = self.ctx.krate.types.intern(Type::Class {
                    name: file_name,
                    args: Vec::new(),
                });
                let string_ty = self.ctx.krate.types.intern(Type::String);
                Ok(self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Union(vec![file_ty, string_ty])))
            }
            ("BodyInit", []) => {
                let string_ty = self.ctx.krate.types.intern(Type::String);
                let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                let mut members = vec![string_ty];
                // The spec's `BodyInit` is
                // `ReadableStream | XMLHttpRequestBodyInit`, and the second is
                // `Blob | BufferSource | FormData | URLSearchParams | string`.
                // `BufferSource` is `ArrayBufferView | ArrayBuffer`, so the
                // eleven element views belong here too: they are arms a caller
                // really passes (`new Response(encoder.encode(text))`), and
                // leaving them out meant a `BodyInit`-annotated parameter never
                // mentioned the byte family at all.
                for arm in smelt_stdlib::TYPED_ARRAY_CLASS_NAMES {
                    let name = self.intern_type_name(arm);
                    members.push(self.ctx.krate.types.intern(Type::Class {
                        name,
                        args: Vec::new(),
                    }));
                }
                for arm in [
                    "ArrayBuffer",
                    "Blob",
                    "FormData",
                    "URLSearchParams",
                    "ReadableStream",
                ] {
                    let name = self.intern_type_name(arm);
                    members.push(self.ctx.krate.types.intern(Type::Class {
                        name,
                        args: Vec::new(),
                    }));
                }
                members.push(none_ty);
                Ok(self.ctx.krate.types.intern(Type::Union(members)))
            }
            // `RegExpMatchArray` and `RegExpExecArray` are the lib's names for
            // the value `match`/`exec` return, which Smelt models as the match
            // class. Left opaque, an annotated parameter was a nominal class the
            // match value erased into, and `m[1]` read `undefined`. A source
            // declaration of the name wins.
            (lib_name @ ("RegExpMatchArray" | "RegExpExecArray"), [])
                if !self.source_declares_type(lib_name) =>
            {
                Ok(self.match_result_type())
            }
            // The names ECMA-402's declarations give texts, and what a call takes as its locales.
            (
                "Intl.DateTimeFormatPartTypes"
                | "Intl.UnicodeBCP47LocaleIdentifier"
                | "Intl.BCP47LanguageTag",
                [],
            ) => Ok(self.ctx.krate.types.intern(Type::String)),
            ("Intl.LocalesArgument", []) => {
                let string = self.ctx.krate.types.intern(Type::String);
                let list = self.ctx.krate.types.intern(Type::List(string));
                let given = self.ctx.krate.types.intern(Type::Union(vec![string, list]));
                Ok(self
                    .ctx
                    .krate
                    .types
                    .intern(Type::Optional(given, smelt_hir::Absence::Undefined)))
            }
            ("Capitalize" | "Uncapitalize" | "Uppercase" | "Lowercase", [_]) => {
                Ok(self.ctx.krate.types.intern(Type::String))
            }
            ("Array" | "ArrayLike" | "ReadonlyArray", [item]) => {
                let lowered_item = self.ts_type_to_hir(item)?;
                Ok(self.ctx.krate.types.intern(Type::List(lowered_item)))
            }
            // `Iterable<T>` is the interface `{ [Symbol.iterator](): Iterator<T> }`,
            // lowered as Smelt lowers any one-method interface: the method
            // itself, `() => Iterator<T>` (`iterable_thunk_type`). A consumer
            // calls it for a fresh iterator each time it iterates, so the
            // value is lazy (an infinite iterable works, and its side effects
            // interleave with the consumer's as in Node) and re-iterable (an
            // array iterated twice restarts). It used to be `T[]`, which
            // drained the argument into a list at the call.
            ("Iterable", [item]) => {
                let lowered_item = self.ts_type_to_hir(item)?;
                Ok(self.iterable_thunk_type(lowered_item))
            }
            // `Partial<X>` of a concrete interface record is its OWN record
            // with every field optional. Lowering it as `X` made the fields of
            // `merge(options: Partial<Options>)` required: the call filled the
            // missing ones with defaults, and `{ ...defaults, ...options }`
            // then overwrote the real defaults with them.
            // The WebIDL byte-source aliases of the TypeScript lib, as the
            // unions they are: a `BufferSource` is a view or its storage, and
            // an `ArrayBufferView` a typed array or a `DataView`. Smelt models
            // each member concretely and reads a union of them through its
            // live arm, so the alias needs no opaque class of its own.
            ("BufferSource" | "AllowSharedBufferSource", []) => {
                Ok(self.byte_source_union_type(true))
            }
            ("ArrayBufferView", []) => Ok(self.byte_source_union_type(false)),
            ("Partial", [item]) => {
                let base = self.ts_type_to_hir(item)?;
                let span = self.span(reference.span.start, reference.span.end);
                Ok(self
                    .partial_record_type(base, span)?
                    .unwrap_or_else(|| self.mapped_over(base)))
            }
            // `Readonly` changes no property's presence or storage.
            ("Readonly", [item]) => {
                let base = self.ts_type_to_hir(item)?;
                Ok(self.mapped_over(base))
            }
            // The lib's intrinsic `NoInfer<T>` only stops inference at the
            // position it is written at; its values are exactly `T`'s. A
            // source declaration of the name wins.
            ("NoInfer", [item]) if !self.source_declares_type("NoInfer") => {
                self.ts_type_to_hir(item)
            }
            ("Required", [item]) => {
                let base = self.ts_type_to_hir(item)?;
                let span = self.span(reference.span.start, reference.span.end);
                Ok(self
                    .required_record_type(base, span)?
                    .unwrap_or_else(|| self.mapped_over(base)))
            }
            ("Extract", [base, extracted]) => self
                .extracted_arms(base, extracted)?
                .map_or_else(|| self.ts_type_to_hir(extracted), Ok),
            ("Exclude", [base, excluded]) => {
                let base_ty = self.ts_type_to_hir(base)?;
                if let Some(others) = self.arms_without(base_ty, excluded)? {
                    return Ok(others);
                }
                let excluded_ty = self.ts_type_to_hir(excluded)?;
                Ok(self.union_without_members(base_ty, excluded_ty))
            }
            // A `K` still free here keeps the base; the call that fixes it
            // reshapes the result (`call_result_shaped_by_checker`).
            ("Pick", [base, keys]) => {
                let lowered = self.ts_type_to_hir(base)?;
                let span = self.span(reference.span.start, reference.span.end);
                let picked = match self.literal_record_keys(keys) {
                    Some(selected) => self.picked_record_type(lowered, &selected, span)?,
                    None => None,
                };
                Ok(picked.unwrap_or_else(|| self.mapped_over(lowered)))
            }
            ("Set" | "ReadonlySet" | "WeakSet", [item]) => {
                let lowered_item = self.ts_type_to_hir(item)?;
                Ok(self.ctx.krate.types.intern(Type::Set(lowered_item)))
            }
            ("Record", [key, value]) => self.record_type(key, value, reference.span),
            // A `WeakMap<K, V>`/`WeakSet<T>` is the same keyed store as a
            // `Map`/`Set` whose value is marked weak when constructed
            // (`ModuleBuilder::weak_collection_of`): its type is the store's.
            ("Map" | "ReadonlyMap" | "WeakMap", [key, value]) => {
                // A `Map<K, V>` annotation lowers to the distinct `JsMap` variant
                // (not `Dict`) so the source Map spelling survives interning and
                // erasure can stamp the `__smelt_map` marker. `JsMap` shares all
                // of `Dict`'s machinery and is interchangeable with it under
                // assignability, so this does not reject `Record`-shaped flows.
                let lowered_key = self.ts_type_to_hir(key)?;
                let lowered_value = self.ts_type_to_hir(value)?;
                Ok(self
                    .ctx
                    .krate
                    .types
                    .intern(Type::JsMap(lowered_key, lowered_value)))
            }
            // `Promise.allSettled`'s entry types: concrete records and the
            // tagged union over them (`settled_result`), not erased lib names.
            ("PromiseSettledResult", [item])
                if !self.source_declares_type("PromiseSettledResult") =>
            {
                let value = self.ts_type_to_hir(item)?;
                Ok(self.settled_result_type(value))
            }
            ("PromiseFulfilledResult", [item])
                if !self.source_declares_type("PromiseFulfilledResult") =>
            {
                let value = self.ts_type_to_hir(item)?;
                Ok(self.fulfilled_result_type(value))
            }
            ("PromiseRejectedResult", [])
                if !self.source_declares_type("PromiseRejectedResult") =>
            {
                Ok(self.rejected_result_type())
            }
            ("Promise", [item]) => {
                let lowered_item = self.ts_type_to_hir(item)?;
                Ok(self.ctx.krate.types.intern(Type::Future(lowered_item)))
            }
            ("Awaited", [item])
                if !self.source_declares_type("Awaited")
                    && let Some(awaited) = self.awaited_type(item) =>
            {
                Ok(awaited)
            }
            // The lib's synchronous iterator interfaces are the object a
            // `for...of` drives: `next()` answering `IteratorResult<T, R>`,
            // and `return()` on early exit. Smelt's typed iterator is the
            // generator carrier (`SmeltGenerator<T, R, N>`, a shared handle
            // to one `next` state machine), so `Iterator<T, R, N>` is that
            // type; a hand-written iterator object reaches it through the
            // adapter of `lowering::stmt::iterator_protocol`. The lib's `any`
            // defaults are `undefined`: a `TReturn` the source leaves open is
            // the `undefined` a hand-written `{ done: true }` step carries, and
            // a `TNext` it leaves open is the nothing `for...of` passes to
            // `next()` (see `docs/design/iterator-protocol.md`).
            ("Iterator" | "IterableIterator" | "IteratorObject", [yielded, rest @ ..])
                if rest.len() <= 2 =>
            {
                let yield_ty = self.ts_type_to_hir(yielded)?;
                let return_ty = match rest.first() {
                    Some(returned) => self.ts_type_to_hir(returned)?,
                    None => self.ctx.krate.types.intern(Type::UNDEFINED),
                };
                let next_ty = match rest.get(1) {
                    Some(resumed) => self.ts_type_to_hir(resumed)?,
                    None => self.ctx.krate.types.intern(Type::UNDEFINED),
                };
                Ok(self.ctx.krate.types.intern(Type::Generator {
                    is_async: false,
                    yield_ty,
                    return_ty,
                    next_ty,
                }))
            }
            // What the built-in collections' `keys()`, `values()` and
            // `entries()` answer: an iterator that returns `undefined`.
            ("MapIterator" | "SetIterator" | "ArrayIterator" | "StringIterator", [yielded]) => {
                let yield_ty = self.ts_type_to_hir(yielded)?;
                Ok(self.collection_iterator_type(yield_ty))
            }
            // A step of that protocol, `{ value: T, done: false }` or
            // `{ value: R, done: true }`: the step type `next()` answers
            // (`SmeltGeneratorResult<T, R>`), whichever iterator produced it.
            ("IteratorResult", [yielded, rest @ ..]) if rest.len() <= 1 => {
                let yield_ty = self.ts_type_to_hir(yielded)?;
                let return_ty = match rest.first() {
                    Some(returned) => self.ts_type_to_hir(returned)?,
                    None => self.ctx.krate.types.intern(Type::UNDEFINED),
                };
                Ok(self.ctx.krate.types.intern(Type::GeneratorResult {
                    yield_ty,
                    return_ty,
                }))
            }
            ("IteratorYieldResult", [yielded]) => {
                let yield_ty = self.ts_type_to_hir(yielded)?;
                let return_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                Ok(self.ctx.krate.types.intern(Type::GeneratorResult {
                    yield_ty,
                    return_ty,
                }))
            }
            (kind @ ("Generator" | "AsyncGenerator"), [yielded]) => {
                let yield_ty = self.ts_type_to_hir(yielded)?;
                let return_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
                let next_ty = self.erase(ErasureReason::UnfilledGeneric);
                Ok(self.ctx.krate.types.intern(Type::Generator {
                    is_async: kind == "AsyncGenerator",
                    yield_ty,
                    return_ty,
                    next_ty,
                }))
            }
            (kind @ ("Generator" | "AsyncGenerator"), [yielded, returned]) => {
                let yield_ty = self.ts_type_to_hir(yielded)?;
                let return_ty = self.ts_type_to_hir(returned)?;
                let next_ty = self.erase(ErasureReason::UnfilledGeneric);
                Ok(self.ctx.krate.types.intern(Type::Generator {
                    is_async: kind == "AsyncGenerator",
                    yield_ty,
                    return_ty,
                    next_ty,
                }))
            }
            (kind @ ("Generator" | "AsyncGenerator"), [yielded, returned, resumed]) => {
                let yield_ty = self.ts_type_to_hir(yielded)?;
                let return_ty = self.ts_type_to_hir(returned)?;
                let next_ty = self.ts_type_to_hir(resumed)?;
                Ok(self.ctx.krate.types.intern(Type::Generator {
                    is_async: kind == "AsyncGenerator",
                    yield_ty,
                    return_ty,
                    next_ty,
                }))
            }
            // `Parameters<F>` and `ConstructorParameters<C>` ask the same
            // question of two different callable positions: the tuple of
            // parameter types a value is called with. `typeof C` for a class
            // already resolves to that class's CONSTRUCTOR function type, so
            // both spellings read `params` off a `Type::Function` and differ in
            // nothing else — which is why they share one arm rather than one
            // being a special case of the other.
            //
            // Without `ConstructorParameters` here the name fell through to the
            // ordinary type-reference path, resolved to no interface and no
            // alias, and produced a type that is neither a list, a tuple, nor
            // erased; a rest parameter annotated with it then blocked the whole
            // build with `rest parameter type must resolve to an array type`.
            // Hono's `src/client/types.ts` is exactly that shape
            // (`webSocket?: (...args: ConstructorParameters<typeof WebSocket>) => WebSocket`),
            // and it stopped the crate from being emitted at all.
            ("Parameters" | "ConstructorParameters", [function_arg]) => {
                let function_ty = self.ts_type_to_hir(function_arg)?;
                let function_ty = self.callable_view_or_self(function_ty);
                if let Some(Type::Function(function_ty_data)) =
                    self.ctx.krate.types.get(function_ty).cloned()
                {
                    // `(...args: A) => R` takes exactly the argument list `A`
                    // (`docs/design/variadic-callable-generics.md`, Rule A).
                    if let ([only], Some(0)) =
                        (function_ty_data.params.as_slice(), function_ty_data.rest)
                        && self.is_argument_list_param(*only)
                    {
                        return Ok(*only);
                    }
                    Ok(self
                        .ctx
                        .krate
                        .types
                        .intern(Type::Tuple(function_ty_data.params)))
                } else {
                    // Not a callable this lowering can read a signature off — a
                    // host constructor with no modeled signature, or a type
                    // parameter. The honest answer is then "some arguments,
                    // shape unknown", which is what an erased array says.
                    let item = self.erase(ErasureReason::TypeLevel);
                    Ok(self.ctx.krate.types.intern(Type::List(item)))
                }
            }
            ("ReturnType", [function_arg]) => {
                let function_ty = self.ts_type_to_hir(function_arg)?;
                let function_ty = self.callable_view_or_self(function_ty);
                if let Some(Type::Function(function_ty_data)) =
                    self.ctx.krate.types.get(function_ty)
                {
                    Ok(function_ty_data.return_ty)
                } else {
                    Ok(self.erase(ErasureReason::TypeLevel))
                }
            }
            _ => {
                let symbol = self.resolve_type_reference_symbol(&name_text);
                if let Some(interface) = self.find_interface(symbol).cloned()
                    && !self.alias_shadows_interface(symbol, &name_text)
                {
                    let lowered_args = args
                        .iter()
                        .map(|arg| self.ts_type_to_hir(arg))
                        .collect::<Result<Vec<_>, _>>()?;
                    let substitutions = self.type_argument_substitution(
                        &interface.type_params,
                        &lowered_args,
                        self.span(reference.span.start, reference.span.end),
                    )?;
                    // A constructor-only interface such as `interface
                    // MapCacheConstructor { new (): MapCache }` is a typed
                    // constructor slot, not a data record: it carries only a
                    // construct signature. Lower it to that constructor's
                    // `Type::Function` so a value of the interface type flows
                    // through the closure / `new value()` machinery and the
                    // construction keeps the concrete constructed type instead of
                    // erasing to `unknown`.
                    if let Some(function_ty) =
                        self.interface_construct_slot_type(symbol, &substitutions)
                    {
                        return Ok(function_ty);
                    }
                    if let Some(function_ty) = self.interface_function_type(symbol, &substitutions)
                    {
                        return Ok(function_ty);
                    }
                    let instantiated_args = interface
                        .type_params
                        .iter()
                        .map(|param| {
                            substitutions.get(&param.name).copied().unwrap_or_else(|| {
                                self.ctx
                                    .krate
                                    .types
                                    .intern(Type::TypeParam { name: param.name })
                            })
                        })
                        .collect();
                    return Ok(self.ctx.krate.types.intern(Type::Class {
                        name: symbol,
                        args: instantiated_args,
                    }));
                }
                if let Some(alias) = self.visible_type_alias(symbol, &name_text).cloned() {
                    let lowered_args = args
                        .iter()
                        .map(|arg| self.ts_type_to_hir(arg))
                        .collect::<Result<Vec<_>, _>>()?;
                    let substitutions = self.type_argument_substitution(
                        &alias.type_params,
                        &lowered_args,
                        self.span(reference.span.start, reference.span.end),
                    )?;
                    // `T | null` / `T | undefined` lowers to `Optional<T>`:
                    // it is a union too, so the fields of its object arm
                    // (recorded as the alias's fields) do not make it a
                    // record of its own. Resolving it to a nominal record
                    // named after the alias, which no struct backs, erased it.
                    let alias_is_union = matches!(
                        self.ctx.krate.types.get(alias.ty),
                        Some(Type::Union(_) | Type::Optional(..))
                    );
                    let substituted_alias_ty =
                        self.substitute_type_params(alias.ty, &substitutions);
                    let reference_span = self.span(reference.span.start, reference.span.end);
                    let shaped = self.alias_reference_shaped_by_checker(
                        substituted_alias_ty,
                        reference.span.start,
                        reference.span.end,
                        reference_span,
                    )?;
                    if shaped != substituted_alias_ty {
                        return Ok(shaped);
                    }
                    let alias_has_fields = self
                        .types
                        .alias_fields(symbol)
                        .is_some_and(|fields| !fields.is_empty());
                    if alias_has_fields
                        && !alias_is_union
                        && self.function_member_type(substituted_alias_ty).is_none()
                    {
                        // No struct has the alias's name. `type WithId<T> = T &
                        // { id: string }` has properties only at a `T`, and
                        // the checker says which ones `WithId<User>` has.
                        if let Some(record) = self.alias_reference_record(reference.span) {
                            return Ok(record);
                        }
                        let instantiated_args = alias
                            .type_params
                            .iter()
                            .map(|param| {
                                substitutions.get(&param.name).copied().unwrap_or_else(|| {
                                    self.ctx
                                        .krate
                                        .types
                                        .intern(Type::TypeParam { name: param.name })
                                })
                            })
                            .collect();
                        return Ok(self.ctx.krate.types.intern(Type::Class {
                            name: symbol,
                            args: instantiated_args,
                        }));
                    }
                    if !alias_is_union
                        && let Some(function_ty) = self.function_member_type(substituted_alias_ty)
                    {
                        if let Some(fields) = self.types.alias_fields(symbol).cloned()
                            && !fields.is_empty()
                        {
                            let fields = self.substituted_fields(&fields, &substitutions);
                            self.types.set_callable_fields(function_ty, fields.clone());
                            self.ctx.callable_fields.write().insert(function_ty, fields);
                        }
                        return Ok(function_ty);
                    }
                    return Ok(substituted_alias_ty);
                }
                if let Some(module) = self.unresolvable_type_import_module(&name_text) {
                    return Err(SmeltError::unsupported(
                        self.span(reference.span.start, reference.span.end),
                        format!(
                            "the type `{name_text}` is imported from `{module}`, which is one of this project's own sources but is not part of the crate, so nothing declares it: the reference has no shape (a nominal stand-in for it erases every union that contains it)"
                        ),
                    ));
                }
                let mut lowered_args = args
                    .iter()
                    .map(|arg| self.ts_type_to_hir(arg))
                    .collect::<Result<Vec<_>, _>>()?;
                // A reference to a generic CLASS may omit trailing type
                // arguments the declaration defaults (`class Context<E extends
                // Env = any, P extends string = any, I extends Input = {}>`
                // referenced as `Context<E>` means `Context<E, any, {}>`), and a
                // declaration whose parameters are all defaulted may be written
                // with no argument list at all. Interfaces and type aliases
                // already take their defaults above, through
                // `type_argument_substitution`; classes fall through to this
                // arm, so without this the HIR carried a SHORT argument list and
                // every later stage — including Rust emission, where the arity
                // is checked — saw a reference of the wrong arity.
                //
                // See `type_arguments_with_defaults` for the rule and for why an
                // `any` default is a genuine dynamic boundary rather than an
                // erasure this lowering chose.
                // The prepass registry answers first: it covers every class the
                // crate declares, including ones not lowered yet. `find_class`
                // is the fallback for a class that reached the crate some other
                // way (a merged declaration file, a synthesized constructor
                // function) and therefore has an item but no prepass entry.
                if let Some(class_type_params) = self
                    .ctx
                    .class_type_params
                    .get(&symbol)
                    .cloned()
                    .or_else(|| {
                        self.find_class(symbol)
                            .map(|class| class.type_params.clone())
                    })
                    && let Some(completed) =
                        self.type_arguments_with_defaults(&class_type_params, &lowered_args)
                {
                    lowered_args = completed;
                }
                Ok(self.ctx.krate.types.intern(Type::Class {
                    name: symbol,
                    args: lowered_args,
                }))
            }
        }
    }

    /// `Record<key, value>` of the lib.
    pub(in crate::lowering) fn record_type(
        &mut self,
        key: &oxc::ast::ast::TSType<'_>,
        value: &oxc::ast::ast::TSType<'_>,
        span: oxc::span::Span,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let lowered_value = self.ts_type_to_hir(value)?;
        let lowered_key = match self.record_key_type_to_hir(key, span) {
            Ok(key) => key,
            Err(error) if matches!(self.ctx.krate.types.get(lowered_value), Some(Type::Never)) => {
                drop(error);
                self.ctx.krate.types.intern(Type::String)
            }
            Err(error) => return Err(error),
        };
        Ok(self
            .ctx
            .krate
            .types
            .intern(Type::Dict(lowered_key, lowered_value)))
    }

    /// The module a type name was imported from when the crate cannot have it.
    ///
    /// `Some(specifier)` only for the one case that is a genuine gap rather
    /// than a modelling choice: the name came from a RELATIVE specifier that
    /// resolves to a file the manifest's own source roots contain (excludes
    /// already applied) and that the dependency closure did not reach, so no
    /// module in the crate declares it and no later module will. That is the
    /// shape that erased Hono's `ResponseHeadersInit` for weeks — the nominal
    /// `Type::Class` stand-in erases, an erased member makes the whole union
    /// non-concrete, and the resulting `SmeltUnknown` surfaces in the emitter
    /// far from the reference with nothing naming the alias.
    ///
    /// Everything else keeps the nominal fallback, deliberately:
    ///
    /// * **A cyclic type-only import of an in-crate declaration.** Hono's
    ///   `types.ts` names `Context` from `./context` while `context.ts` imports
    ///   `types.ts`; whichever lowers first sees the other's declarations
    ///   missing. The module IS in the crate, so this returns `None`.
    /// * **A types-only external package.** remeda imports `Simplify` from
    ///   `type-fest`, which is not a crate module and never will be. A bare
    ///   specifier returns `None`.
    /// * **An excluded module.** `[sources] exclude` promises that excluding a
    ///   module removes its implementation, not its type surface, so an
    ///   excluded file is not in the source-root set this consults and returns
    ///   `None`.
    fn unresolvable_type_import_module(&self, name_text: &str) -> Option<String> {
        if self.ctx.project_sources_outside_crate.is_empty() {
            return None;
        }
        let module = self.imports.import_source(name_text)?;
        if !module.starts_with('.') {
            return None;
        }
        self.module_key
            .relative_candidates(module)
            .iter()
            .any(|candidate| {
                self.ctx
                    .project_sources_outside_crate
                    .contains(candidate.as_str())
            })
            .then(|| module.to_owned())
    }

    /// Lower a constructor-only interface to its typed constructor slot.
    ///
    /// A constructor-only interface (`interface MapCacheConstructor { new ():
    /// MapCache }`) carries a construct signature and no data fields or call
    /// signatures. At runtime it is an ordinary callable value that `new
    /// value()` invokes to produce the constructed type, so the honest lowering
    /// is the constructor's [`Type::Function`] — exactly the shape a `new (args)
    /// => T` constructor-type annotation lowers to (see `constructor_type_to_hir`).
    /// Type arguments already resolved for the reference are substituted into the
    /// signature so generic constructor slots keep their instantiated parameter
    /// and constructed types.
    ///
    /// Returns `None` when the interface is not a pure constructor slot (it has
    /// data fields, method fields, or call signatures), so a mixed
    /// callable-object interface still lowers as a class record and its member
    /// lookups are unaffected.
    pub(in crate::lowering) fn interface_construct_slot_type(
        &mut self,
        name: smelt_hir::Symbol,
        substitutions: &HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        let signatures = self.interfaces.construct_signatures(name).cloned()?;
        let signature = signatures.first()?;
        // Only a *pure* constructor slot lowers to a callable: an interface that
        // also carries data/method fields or a call signature is a mixed
        // callable-object surface, which stays a class record here.
        let has_other_members = self
            .find_interface(name)
            .is_some_and(|interface| !interface.fields.is_empty())
            || self
                .interfaces
                .call_signatures(name)
                .is_some_and(|call_sigs| !call_sigs.is_empty());
        if has_other_members {
            return None;
        }
        Some(self.instantiate_signature(signature, substitutions))
    }

    /// The function type an interface names when a function has every member it
    /// declares: one call signature, and beside it only `name` and `length`,
    /// which `Function.prototype` gives each function.
    ///
    /// Any function is a value of such an interface as it stands, so the value
    /// is the function itself: a record holding it would be another object, with
    /// a `name` to fill and an identity of its own (`c === f`).
    ///
    /// `None` for an interface with a member of its own, a base, overloads, or a
    /// signature with type parameters of its own, and for one whose signature
    /// leads back to it (`interface Chain { (x: number): Chain }`): a function
    /// type cannot contain itself, so that one needs a name.
    pub(in crate::lowering) fn interface_function_type(
        &mut self,
        name: smelt_hir::Symbol,
        substitutions: &HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        let [signature] = self.interfaces.call_signatures(name)?.as_slice() else {
            return None;
        };
        let signature = signature.clone();
        let interface = self.find_interface(name)?;
        let of_every_function = interface.extends.is_empty()
            && interface.methods.is_empty()
            && interface.fields.iter().all(|field| {
                self.ctx
                    .krate
                    .names
                    .get(field.name)
                    .or_else(|| self.ctx.krate.symbols.get(field.name))
                    .is_some_and(|text| matches!(text, "__smelt_call" | "name" | "length"))
            })
            && self.interfaces.index_value(name).is_none()
            && self
                .interfaces
                .construct_signatures(name)
                .is_none_or(Vec::is_empty);
        let declared = interface
            .type_params
            .iter()
            .map(|param| param.name)
            .collect::<Vec<_>>();
        let parts = || {
            signature
                .params
                .iter()
                .copied()
                .chain([signature.return_ty])
        };
        if !of_every_function
            || parts().any(|part| {
                self.names_other_type_param(part, &declared)
                    || self.call_signatures_lead_to(part, name, &mut Vec::new())
            })
        {
            return None;
        }
        Some(self.instantiate_signature(&signature, substitutions))
    }

    /// Whether `ty` mentions a type parameter that is not one of `declared`.
    fn names_other_type_param(
        &self,
        ty: smelt_hir::TypeId,
        declared: &[smelt_hir::Symbol],
    ) -> bool {
        self.ctx.krate.types.holds(ty, |kind| {
            kind.param().is_some_and(|name| !declared.contains(&name))
        })
    }

    /// Whether `ty` mentions the interface `name`, itself or in the call
    /// signature of an interface it mentions. `seen` holds the ones followed.
    fn call_signatures_lead_to(
        &self,
        ty: smelt_hir::TypeId,
        name: smelt_hir::Symbol,
        seen: &mut Vec<smelt_hir::Symbol>,
    ) -> bool {
        self.ctx.krate.types.search(ty, |_, kind| {
            let Type::Class {
                name: mentioned, ..
            } = kind
            else {
                return Step::Into;
            };
            if *mentioned == name {
                return Step::Found;
            }
            if seen.contains(mentioned) {
                return Step::Into;
            }
            seen.push(*mentioned);
            let leads = self
                .interfaces
                .call_signatures(*mentioned)
                .into_iter()
                .flatten()
                .flat_map(|signature| {
                    signature
                        .params
                        .iter()
                        .copied()
                        .chain([signature.return_ty])
                })
                .any(|part| self.call_signatures_lead_to(part, name, seen));
            Step::found_or_into(leads)
        })
    }

    /// Return the full source path for a qualified type name.
    pub(in crate::lowering) fn qualified_type_name_text(
        qualified: &oxc::ast::ast::TSQualifiedName<'_>,
    ) -> String {
        let left = match &qualified.left {
            TSTypeName::IdentifierReference(left) => left.name.to_string(),
            TSTypeName::QualifiedName(left) => Self::qualified_type_name_text(left),
            TSTypeName::ThisExpression(_) => "<unknown>".to_owned(),
        };
        format!("{left}.{}", qualified.right.name)
    }

    /// Resolve a source type reference through local import aliases to its declared symbol.
    ///
    /// A name this module DECLARES and that is ambiguous across the crate is
    /// answered first, with this module's own rendering of it. That has to come
    /// before every crate-wide lookup below: `find_type_alias` and the
    /// by-name item map are keyed by the bare spelling, whose entry for an
    /// ambiguous name is whichever module registered last, so without this a
    /// module's own `interface Context` annotation resolved to another module's
    /// `class Context` (the cross-kind half of H61, and Hono's 437 `E0609`).
    /// The rename map answers `None` for every unambiguous name, so nothing
    /// about a crate without a collision changes.
    pub(in crate::lowering) fn resolve_type_reference_symbol(
        &mut self,
        name_text: &str,
    ) -> smelt_hir::Symbol {
        // A lexically scoped declaration (a block-local class, alias or
        // interface reusing a name) is the one in sight.
        if let Some(symbol) = self.classes.scoped_type_name(name_text) {
            return symbol;
        }
        for qualified in self.types.enclosing_names(name_text) {
            let symbol = self.declared_type_name_symbol(name_text, &qualified);
            if self.ctx.declares_type_named(symbol) {
                return symbol;
            }
        }
        if let Some(symbol) = self.module_qualified_type_name(name_text) {
            return symbol;
        }
        if let Some(symbol) = self.imported_type_name(name_text) {
            return symbol;
        }
        let direct_symbol = self.intern_type_name(name_text);
        // TypeScript declaration merging permits a value namespace/class and a
        // type alias to share a spelling. In type position the alias is
        // authoritative; a barrel value export must not hide its union shape.
        if self.find_type_alias(direct_symbol).is_some() {
            return direct_symbol;
        }
        if let Some(symbol) = self.classes.scoped_type_name(name_text) {
            return symbol;
        }
        if let Some(item) = self.items.get(name_text).copied() {
            match self.item_ref(item) {
                Item::TypeAlias(alias) => return alias.name,
                Item::Interface(interface) => return interface.name,
                Item::Class(class) => return class.name,
                _ => {}
            }
        }
        direct_symbol
    }

    /// The symbol of the type an imported name refers to: the one its declaring
    /// module gives the declaration.
    ///
    /// The module graph answers from the source text, so this does not depend on
    /// the declaring module being lowered. In an import cycle it is not: Hono's
    /// `types.ts` and `context.ts` import each other, and a `Context<E>` in the
    /// one lowered first has to name the class all the same, not
    /// `reg-exp-router/node.ts`'s unrelated `interface Context`.
    ///
    /// `None` when the name is not imported, or the import names no type
    /// declaration of the crate.
    fn imported_type_name(&mut self, name_text: &str) -> Option<smelt_hir::Symbol> {
        let declared = self.imported_declaration(name_text)?;
        if !self
            .ctx
            .module_graph
            .module(&declared.module)?
            .declares_type(&declared.name)
        {
            return None;
        }
        Some(self.type_symbol_of(&declared))
    }

    /// The symbol of the type `declared`.
    pub(in crate::lowering) fn type_symbol_of(
        &mut self,
        declared: &QualifiedExport,
    ) -> smelt_hir::Symbol {
        let rendered = self.rendered_type_name(declared);
        let symbol = self.ctx.krate.symbols.intern(&rendered);
        self.ctx.krate.names.record(symbol, &declared.name);
        symbol
    }

    /// The Rust name of the type `declared`.
    fn rendered_type_name(&self, declared: &QualifiedExport) -> String {
        self.ctx
            .type_renames
            .get(&declared.module)
            .and_then(|renames| renames.get(&declared.name))
            .unwrap_or(&declared.name)
            .clone()
    }

    /// The symbol of the type `declared`, once some module names it.
    pub(in crate::lowering) fn declared_type_symbol(
        &self,
        declared: &QualifiedExport,
    ) -> Option<smelt_hir::Symbol> {
        let rendered = self.rendered_type_name(declared);
        self.ctx.krate.symbols.lookup_rendered(&rendered, &rendered)
    }

    /// Whether the module declares a type of this name.
    ///
    /// A declaration can appear after the reference that needs to know about it,
    /// so the interface registry is not yet populated when the question is asked.
    pub(in crate::lowering) fn source_declares_type(&self, name: &str) -> bool {
        self.source_facts.declares_type(name)
    }

    /// A homomorphic mapped utility (`Partial`, `Required`, `Readonly`, a
    /// `Pick` whose keys are still free) over `base` that lowering did not
    /// resolve to a record. Over a type parameter TypeScript defers it, and its
    /// values are no longer `base`'s: a `typeof` test narrows them as objects.
    /// Over any other base the interner stores `base` itself.
    fn mapped_over(&mut self, base: smelt_hir::TypeId) -> smelt_hir::TypeId {
        self.ctx.krate.types.intern(Type::Mapped(base))
    }
}

/// `Parameters<F>` and `ReturnType<F>` of a parameter with a callable view.
impl ModuleBuilder<'_> {
    /// The function type the values of `ty` are read as when `ty` is a
    /// parameter with a callable view, else `ty`: what `Parameters<F>` and
    /// `ReturnType<F>` read their function type off.
    fn callable_view_or_self(&self, ty: smelt_hir::TypeId) -> smelt_hir::TypeId {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { name })
                if self.ctx.callable_view_type_params.contains_key(name) =>
            {
                self.type_param_constraint_or_self(ty)
            }
            _ => ty,
        }
    }
}
