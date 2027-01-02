//! Synthetic standard-library class recognition shared by frontends and codegen.

use crate::py_library::{PyLibraryClass, py_library_class_of_symbol};

/// Standard-library class modeled with dedicated runtime support instead of
/// user-defined struct emission.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[non_exhaustive]
pub enum StdlibClass {
    /// JavaScript `Date`, represented by timestamp and date helper operations.
    Date,
    /// WHATWG `Headers`, backed by the generated concrete `SmeltHeaders`
    /// runtime type (a case-insensitive, insertion-ordered header multi-map).
    /// Reads keep their exact types: `get` is `string | null`, `has` is a
    /// boolean, `getSetCookie` is a string list.
    Headers,
    /// JavaScript `Map`, represented by dictionary HIR values.
    Map,
    /// Synthetic `RegExp` match result (`RegExp.exec` / `String.matchAll`),
    /// backed by the generated concrete `SmeltMatch` runtime type. Consumer
    /// reads (`m[0]`, `m.index`, `m.input`, `m.groups.name`) resolve to typed
    /// accessors on `SmeltMatch` instead of the erased `SmeltUnknown` path.
    Match,
    /// Synthetic named-capture-group accessor for `matchResult.groups`. It is
    /// the same underlying `SmeltMatch` value; a `.name` read on it resolves to
    /// the typed named-group accessor.
    MatchGroups,
    /// Remeda parser helper result class synthesized during TypeScript lowering.
    MatchFnResult,
    /// A raised Python exception of any class, builtin or user-defined, backed
    /// by the generated concrete `SmeltPyException` runtime type (the class's
    /// name chain up to `BaseException` and the constructor arguments).
    /// Python exception classes carry no fields of their own here, so one
    /// type holds every one of them, and an `except` clause naming a base
    /// binds an instance of any subclass.
    PyException,
    /// `e.args` of a Python exception, backed by the generated concrete
    /// `SmeltPyExceptionArgs` runtime type. `BaseException.args` is
    /// `tuple[Any, ...]`: its elements have no static type, so the value
    /// offers only what every element has, its `str` and `repr`.
    PyExceptionArgs,
    /// `e.value` of a Python `StopIteration`, backed by the generated concrete
    /// `SmeltPyExceptionArg` runtime type: its first argument, or `None`.
    /// `StopIteration.value` is `Any`, so like an element of `args` the value
    /// offers only its `str` and `repr`.
    PyExceptionValue,
    /// A Python exception class as a value (`type[BaseException]`), backed by
    /// the generated concrete `SmeltPyExceptionClass` runtime type.
    PyExceptionClass,
    /// Where a Python exception keeps its `__context__`, backed by the generated
    /// concrete `SmeltPyExceptionContext` runtime type.
    PyExceptionContext,
    /// The traceback of a raised Python exception (`TracebackType`), backed by
    /// the generated concrete `SmeltPyTraceback` runtime type: the program can
    /// hold it and pass it on, and it has no attribute.
    PyTraceback,
    /// Python's `collections.deque[T]`, backed by the generated concrete
    /// `SmeltPyDeque<T>` runtime type (a shared `VecDeque` with an optional
    /// bound). The class's one type argument is the element type.
    PyDeque,
    /// Python's `collections.Counter[K]`, backed by the generated concrete
    /// `SmeltPyCounter<K>` runtime type (a shared insertion-ordered map from
    /// key to `int` count). The class's one type argument is the key type.
    PyCounter,
    /// Python's `collections.defaultdict[K, V]`, backed by the generated
    /// concrete `SmeltPyDefaultDict<K, V>` runtime type (a shared
    /// insertion-ordered map plus its stored `default_factory`).
    PyDefaultDict,
    /// Python's `collections.OrderedDict[K, V]`, backed by the generated
    /// concrete `SmeltPyOrderedDict<K, V>` runtime type (a shared
    /// insertion-ordered map with `move_to_end` and two-ended `popitem`).
    PyOrderedDict,
    /// Python's `range`, backed by the generated concrete `SmeltPyRange`
    /// runtime type: the immutable sequence a `for` loop over one walks.
    PyRange,
    /// A Python `range` that a program holds, backed by the generated concrete
    /// `SmeltPyRangeObject` runtime type: its start, stop and step.
    PyRangeObject,
    /// A class of the table of Python's standard library
    /// ([`crate::py_library`]), as `pathlib.Path`.
    PyLibrary(PyLibraryClass),
    /// A Python tuple whose length only the run tells (`*args`,
    /// `tuple[T, ...]`), backed by the generated concrete `SmeltPyTuple<T>`
    /// runtime type. The class's one type argument is the item type. A tuple
    /// of a written length is a Rust tuple.
    PyTuple,
    /// Python's `frozenset[T]`, backed by the generated concrete
    /// `SmeltPyFrozenSet<S>` runtime type. The class's one type argument is the
    /// `set` that holds the members.
    PyFrozenSet,
    /// A view of a Python dictionary (`d.keys()`, `d.values()`, `d.items()`),
    /// backed by the generated concrete `SmeltPyView<T>` runtime type. The
    /// class's one type argument is the type of what the view shows.
    PyDictView,
    /// JavaScript `RegExp`, backed by the generated regex runtime shim.
    RegExp,
    /// JavaScript `Set`, represented by set HIR values.
    Set,
    /// WHATWG `URLSearchParams`, backed by the generated concrete
    /// `SmeltUrlSearchParams` runtime type (an ordered, case-sensitive
    /// name/value pair list with `application/x-www-form-urlencoded`
    /// serialization).
    UrlSearchParams,
    /// WHATWG `URL`, backed by the generated concrete `SmeltUrl` runtime type
    /// (a shared, mutable parsed URL whose `searchParams` is a live
    /// `SmeltUrlSearchParams` view of its query).
    Url,
    /// JavaScript `Error` and the other error classes of the language, backed by
    /// the generated concrete `SmeltError` runtime type: a handle on the one
    /// object an error is, so an instance of a program's own subclass kept as an
    /// `Error` is still that instance. Which class it is belongs to the value.
    Error,
    /// `AbortController`, a handle on the record that holds its signal
    /// (`SmeltAbortController`).
    AbortController,
    /// `AbortSignal`, a handle on its shared record (`SmeltAbortSignal`).
    AbortSignal,
    /// `WebCrypto` `CryptoKey`, backed by the generated concrete `SmeltCryptoKey`
    /// runtime type (the algorithm, its hash, the raw key bytes, and the
    /// extractable/usages state `importKey` fixed).
    CryptoKey,
    /// A host constructor read as a value (`Date`, `Map`, `TypeError`,
    /// `Uint8Array`, ...), backed by the generated concrete
    /// `SmeltHostConstructor` runtime type: the constructor's name, compared
    /// by name and erased to the one interned constructor object. Every host
    /// constructor is this one class, so a list of them
    /// (`[Int8Array, Uint8Array]`) is a concrete list rather than a union.
    HostConstructor,
    /// WHATWG `Response`, backed by the generated concrete `SmeltResponse`
    /// runtime type (a status line, a `SmeltHeaders`, and a single-use
    /// `SmeltBody`).
    Response,
    /// WHATWG `Request`, backed by the generated concrete `SmeltRequest`
    /// runtime type (a serialized URL, a method, a `SmeltHeaders`, and the same
    /// single-use `SmeltBody` a response holds).
    Request,
    /// `node:events` `EventEmitter`, backed by the generated concrete
    /// `SmeltEventEmitter` runtime type (an insertion-ordered listener list).
    EventEmitter,
    /// `node:http` `Server`, backed by the generated concrete `SmeltHttpServer`
    /// runtime type (a request handler, a bound address, and a shutdown
    /// signal).
    HttpServer,
    /// `node:http` `IncomingMessage`: the request half of one exchange. Holds
    /// an emitter by COMPOSITION rather than by inheritance, so `req.on('data',
    /// ..)` is the same operation on the same listener list that a plain
    /// `EventEmitter` receiver gets.
    IncomingMessage,
    /// `node:http` `ServerResponse`: the response half of one exchange, and the
    /// only modeled class with settable members (`res.statusCode = 200`).
    ServerResponse,
    /// `node:sqlite` `DatabaseSync`, backed by the generated
    /// `SmeltSqliteDatabase` (one shared `SQLite` connection).
    SqliteDatabase,
    /// `node:sqlite` `StatementSync`, backed by the generated
    /// `SmeltSqliteStatement` (its connection and its SQL text).
    SqliteStatement,
    /// WHATWG `ReadableStream`, as it appears at `Response.body` /
    /// `Request.body`: the BODY HANDLE itself, backed by the generated
    /// `SmeltBody`.
    ///
    /// The stream's own surface (`getReader`, `pipeTo`, `tee`, async iteration)
    /// is deliberately absent — a member call on one is a named blocker — and
    /// what IS modeled is the whole of what the idiom needs: a body is present
    /// or absent (`if (res.body)`, `res.body === null`), it can be handed back
    /// to a constructor (`new Response(res.body, init)`, which SHARES the
    /// handle exactly as passing the response itself does), and `bodyUsed`
    /// reports whether it has been read.
    ///
    /// Typing it as the body's TEXT was considered and rejected: `if (res.body)`
    /// would then answer `false` for an empty-STRING body, where JavaScript
    /// answers `true` because a stream object exists either way. Presence is
    /// exactly what the handle can answer honestly.
    ReadableStream,
    /// WHATWG `TextEncoder`, backed by the generated concrete `SmeltTextEncoder`
    /// runtime type. The spec fixes its encoding at UTF-8, so the value carries
    /// only a JS reference identity and its `encoding` data property.
    TextEncoder,
    /// WHATWG `TextDecoder`, backed by the generated concrete `SmeltTextDecoder`
    /// runtime type (an encoding label plus the reference identity).
    TextDecoder,
    /// ECMA-402 `Intl.DateTimeFormat`, backed by the generated concrete
    /// `SmeltDateFormat` runtime type.
    DateTimeFormat,
    /// `node:crypto`'s `Hash`, backed by the generated concrete `SmeltHash`
    /// runtime type: an algorithm, the bytes fed so far and a finalized flag,
    /// behind a shared cell so `hash.update(a).update(b)` feeds ONE hasher, as
    /// the chained source does.
    NodeHash,
    /// The concrete typed-array FAMILY: an element view over byte storage,
    /// backed by the generated `SmeltTypedArray` runtime type (a kind, a shared
    /// `Rc<RefCell<Vec<u8>>>`, a byte offset, an element count, and a JS
    /// reference identity).
    ///
    /// One stdlib class for all eleven source spellings — `Uint8Array`,
    /// `Int8Array`, ..., `BigUint64Array`. `TextEncoder.encode`, `Blob.bytes()`
    /// and `crypto` all answer a `Uint8Array` under that name. The element
    /// KIND is deliberately not part of the class identity: it is a runtime
    /// property of the value (`Object.prototype.toString.call(view)` reports
    /// it, and reflective construction reads it back off an erased record), so
    /// the eleven share one Rust type and the constructor site — which knows
    /// the source name — selects the kind. `Type::Class { name }` still carries
    /// the source spelling, so nothing about the view's name is lost.
    ///
    /// The erased byte-backed host record (`host_object.rs`) is this class's
    /// BOUNDARY form, not its representation: a view crosses into `SmeltUnknown`
    /// through `IntoSmeltUnknown` (which stamps the marker record) and comes back
    /// through `SmeltFromUnknown`.
    TypedArray,
    /// The concrete byte STORAGE a view reads: `ArrayBuffer`, backed by the
    /// generated `SmeltArrayBuffer` runtime type.
    ///
    /// Separate from [`Self::TypedArray`] because storage interprets no bytes:
    /// it has `byteLength` and `slice` and no elements, which is why
    /// `JSON.stringify(buffer)` is `{}` where a view stringifies as its element
    /// indices.
    ///
    /// `SharedArrayBuffer` is the SAME class: the two constructors differ in
    /// their `[object X]` tag, their `instanceof` answer and the growth
    /// members, and in nothing about the bytes — a `SharedArrayBuffer` is
    /// storage every view reads and writes through, which is what
    /// `SmeltArrayBuffer` already is. Smelt has no worker threads, so the one
    /// behaviour a hand-written Rust pair would actually differ on cannot be
    /// observed; a `shared` flag set at the construction site carries the tag
    /// and the identity, and `Type::Class { name }` keeps the source spelling
    /// so `instanceof` can still tell them apart.
    ArrayBuffer,
    /// The per-call-width view over byte storage: `DataView`, backed by the
    /// generated `SmeltDataView` runtime type.
    ///
    /// Separate from [`Self::TypedArray`] because the element kind is not a
    /// property of the VALUE here — it is an argument of every call
    /// (`view.getInt16(0)` and `view.getFloat64(0)` read the same view), which
    /// is also why endianness is a parameter rather than a fixed
    /// platform-order: a `DataView` defaults to BIG-endian where every typed
    /// array is little-endian. So the width and byte order travel with the
    /// call, and the value carries only its window over the storage.
    DataView,
    /// WHATWG `Blob`, backed by the generated concrete `SmeltBlob` runtime type
    /// (immutable bytes, a MIME type, and optional `File` metadata).
    Blob,
    /// WHATWG `FormData`, backed by the generated concrete `SmeltFormData`
    /// runtime type: an insertion-ordered, case-SENSITIVE name/value pair list
    /// whose values are `string | File`.
    ///
    /// The same pair-list shape as `Headers` and `URLSearchParams`, and it
    /// belongs after `Blob` for the value type: an entry value is a real
    /// two-arm union of MODELED types (`String` and the blob runtime type), so
    /// nothing about it has to be erased. Before `Blob` was concrete this would
    /// have needed a `SmeltUnknown` for the file arm.
    FormData,
    /// WHATWG `File`. Backed by the SAME `SmeltBlob` runtime type: the spec's
    /// `File` is a `Blob` plus exactly two data properties (`name`,
    /// `lastModified`), so a file is a blob whose name is present. Rust has no
    /// inheritance, and modeling the subtype as an optional-name blob is what
    /// makes `file instanceof Blob` free and what the erased record already
    /// does — it stamps `__smelt_file` on top of `__smelt_blob` rather than
    /// carrying a second shape.
    File,
}

impl StdlibClass {
    /// Return whether values of this class carry a `node:events` listener list.
    ///
    /// This is the "has an emitter" test that replaced "is the emitter" once
    /// `IncomingMessage` gained one: Node's `IncomingMessage` extends
    /// `EventEmitter`, so `req.on('data', ..)` must reach the same operation as
    /// `emitter.on('data', ..)`. Answering it from the registry — rather than
    /// from a name comparison at each dispatch site — is what keeps the
    /// frontend's method dispatch, the result typing, and codegen's receiver
    /// rendering agreeing about which receivers are emitters.
    #[must_use]
    pub const fn has_event_emitter(self) -> bool {
        matches!(self, Self::EventEmitter | Self::IncomingMessage)
    }

    /// Return whether values of this class cross the dynamic boundary through
    /// their runtime type's OWN `IntoSmeltUnknown` adapter.
    ///
    /// True for every class backed by a generated runtime type that keeps its
    /// state somewhere other than declared fields — behind a shared cell, in a
    /// closure, in a byte vector. That is the whole set of them, and the reason
    /// they need their own adapter is that the generic struct erasure reads
    /// DECLARED FIELDS and stamps `__smelt_class`: for a prelude type it finds
    /// no fields, so it produces a record with no state and no host identity.
    ///
    /// This drives two things that must not disagree. The emitter routes an
    /// erasure of such a value to `.into_smelt_unknown()` instead of the
    /// declared-field builder, and `instance_of_expr` answers `instanceof` on
    /// an erased value through the marker that same adapter stamps. Both used
    /// to consult their own hand-maintained lists of class names, which is how
    /// the two came apart for the six classes that had neither.
    #[must_use]
    pub const fn erases_through_adapter(self) -> bool {
        matches!(
            self,
            Self::Date
                | Self::Headers
                | Self::UrlSearchParams
                | Self::Url
                | Self::Response
                | Self::Request
                | Self::Blob
                | Self::File
                | Self::RegExp
                | Self::Match
                | Self::TypedArray
                | Self::ArrayBuffer
                | Self::DataView
                | Self::TextEncoder
                | Self::TextDecoder
                | Self::DateTimeFormat
                | Self::NodeHash
                | Self::EventEmitter
                | Self::HttpServer
                | Self::IncomingMessage
                | Self::ServerResponse
                | Self::FormData
                | Self::SqliteDatabase
                | Self::SqliteStatement
                | Self::CryptoKey
                | Self::ReadableStream
                | Self::HostConstructor
                | Self::Error
                | Self::AbortController
                | Self::AbortSignal
        )
    }

    /// Whether the runtime type of this class is a handle on the one object its
    /// values are, wherever their type is not known (`smelt_object_handle!`).
    #[must_use]
    pub const fn is_object_handle(self) -> bool {
        matches!(
            self,
            Self::Error | Self::AbortController | Self::AbortSignal
        )
    }

    /// Return whether a REFLECTED `new <this class>()` may build a marker
    /// record instead of running the class's own constructor.
    ///
    /// Reflected construction — `new (Object.getPrototypeOf(x).constructor)()`,
    /// which es-toolkit's `clone` uses — has only a class NAME to work from, so
    /// for a host class it builds a record carrying that class's identity
    /// marker. That is right for a class whose values ARE records, and wrong
    /// for one backed by a generated runtime type: the record would answer
    /// `instanceof` correctly and then silently fail every method called on it.
    ///
    /// `Date`, `Blob`/`File` and the byte family (`TypedArray`/`ArrayBuffer`)
    /// are the exceptions among the runtime-typed classes, and deliberately:
    /// a `Date` erases to exactly the `{ __smelt_date }` marker record the
    /// reflected constructor builds, and `SmeltDate`'s recovery accepts it. For
    /// each of the others,
    /// the reflected constructor and the erasure adapter build the SAME record
    /// — `smelt-runtime`'s `blob.rs`'s `smelt_blob_record` for a blob, and
    /// `smelt-runtime`'s `byte_buffer.rs`'s `smelt_host_buffer_construct` for a view or its
    /// storage — so the record a reflected `new` produces is exactly the one a
    /// real value erases to, and it answers the whole erased surface
    /// (elements, `slice`, indexed reads, the `[object X]` tag) rather than
    /// standing in for methods that would fail.
    ///
    /// Asking the registry replaces two hand-maintained exclusion lists in
    /// `reflection_prelude`, which is how five of the six classes registered in
    /// round 11 would otherwise have silently become reflectively constructible
    /// as records the moment they gained a marker.
    #[must_use]
    pub const fn reflects_to_marker_record(self) -> bool {
        !self.erases_through_adapter()
            || matches!(
                self,
                Self::Date
                    | Self::Blob
                    | Self::File
                    | Self::TypedArray
                    | Self::ArrayBuffer
                    | Self::DataView
                    | Self::Error
                    | Self::AbortController
                    | Self::AbortSignal
            )
    }

    /// Return whether an ERASED value can be converted BACK into this class's
    /// concrete Rust representation.
    ///
    /// The other half of [`Self::erases_through_adapter`], and deliberately a
    /// separate question: erasing needs only `IntoSmeltUnknown`, while
    /// recovering needs a `SmeltFromUnknown` that can honestly produce a value.
    /// Conflating them is what made the round-10 narrowing rule exclude classes
    /// whose `instanceof` was perfectly answerable.
    ///
    /// It is what lets `x instanceof Headers` NARROW an erased `x`: the
    /// narrowing is emitted exactly where it can be materialized, so the rule
    /// stays general — "there is a sound checked cast for this class" — rather
    /// than becoming a list of spellings. A class without a recovery keeps its
    /// erased type across the guard, because inventing a conversion for it
    /// would be guessing at a representation.
    ///
    /// `HttpServer` is the one class that erases but does NOT recover. A server
    /// is a live listening socket with a handler closure and a tokio shutdown
    /// sender; a record cannot describe one, and the origin registry only helps
    /// for a record that came from an erasure in this same thread. Rather than
    /// fabricate a server that is not listening, narrowing one stays a named
    /// blocker — the honest answer, and the same reason its `instanceof` is
    /// still worth answering: identity is knowable where reconstruction is not.
    ///
    /// `NodeHash` is the same case: a hasher's state is the bytes fed so far
    /// behind a shared cell, and a record cannot hand that cell back.
    ///
    /// `Blob` and `File` both answer true and share one adapter, since they
    /// share one runtime type (see [`Self::File`]).
    #[must_use]
    pub const fn narrows_from_erased(self) -> bool {
        self.erases_through_adapter() && !matches!(self, Self::HttpServer | Self::NodeHash)
    }

    /// Return whether values of this class are a generated concrete Rust type
    /// rather than an erased marker record.
    ///
    /// The question codegen asks when it has to decide whether a class-typed
    /// destination can hold a value at all: a class with a concrete runtime type
    /// is coerced INTO through its `SmeltFromUnknown` recovery, where an erased
    /// one simply takes the `SmeltUnknown` unchanged. Getting it wrong in the
    /// "concrete" direction is silent: the emitter erases into a typed slot and
    /// the generated crate stops compiling (E0308), which is exactly what a
    /// hand-maintained list of spellings produced the moment `ArrayBuffer`
    /// became concrete.
    ///
    /// It is [`Self::erases_through_adapter`] plus the one class that has a
    /// concrete runtime type but no adapter of its own: [`Self::MatchGroups`]
    /// (the same `SmeltMatch` value under a second name).
    #[must_use]
    pub const fn has_concrete_runtime_type(self) -> bool {
        self.erases_through_adapter()
            || matches!(
                self,
                Self::MatchGroups
                    | Self::PyException
                    | Self::PyExceptionArgs
                    | Self::PyExceptionValue
                    | Self::PyExceptionClass
                    | Self::PyExceptionContext
                    | Self::PyTraceback
                    | Self::PyDeque
                    | Self::PyCounter
                    | Self::PyDefaultDict
                    | Self::PyOrderedDict
                    | Self::PyRange
                    | Self::PyRangeObject
                    | Self::PyLibrary(_)
                    | Self::PyTuple
                    | Self::PyFrozenSet
                    | Self::PyDictView
            )
    }

    /// Return whether values of this class are the generated `SmeltBlob` type.
    ///
    /// `Blob` and `File` share one Rust representation (see [`Self::File`]), and
    /// several sites — the emitted Rust type, the erasure adapter, the
    /// pay-for-use gate — need "is this the blob runtime type" rather than
    /// "which of the two spellings is it". Asking the registry keeps those
    /// sites from each re-deriving the pairing.
    #[must_use]
    pub const fn is_blob_runtime_type(self) -> bool {
        matches!(self, Self::Blob | Self::File)
    }

    /// The runtime block of the generated crate this class's values need: one
    /// row per class, matched exhaustively here (inside the crate that
    /// declares the `#[non_exhaustive]` enum), so a new class must name its
    /// block before it compiles. The backend maps each [`ClassRuntime`] to its
    /// own demand, also exhaustively. Blob and File are answered by
    /// [`Self::is_blob_runtime_type`] besides.
    #[must_use]
    pub const fn runtime(self) -> ClassRuntime {
        match self {
            Self::Headers => ClassRuntime::Headers,
            Self::PyException | Self::PyExceptionArgs | Self::PyExceptionValue => {
                ClassRuntime::PyException
            }
            Self::PyExceptionContext => ClassRuntime::PyExceptionContext,
            Self::PyExceptionClass | Self::PyTraceback => ClassRuntime::PyExceptionClass,
            Self::PyDeque | Self::PyCounter | Self::PyDefaultDict | Self::PyOrderedDict => {
                ClassRuntime::PyCollections
            }
            Self::PyRange => ClassRuntime::PyRange,
            Self::PyRangeObject => ClassRuntime::PyRangeObject,
            Self::PyLibrary(class) => match class {
                PyLibraryClass::Path | PyLibraryClass::Stat => ClassRuntime::PyPath,
                PyLibraryClass::Bytes => ClassRuntime::PyBytes,
                PyLibraryClass::TextFile => ClassRuntime::PyFile,
                PyLibraryClass::BinaryFile => ClassRuntime::PyBinaryFile,
                PyLibraryClass::Pattern | PyLibraryClass::Match => ClassRuntime::PyRe,
                PyLibraryClass::ArgumentParser | PyLibraryClass::Commands => {
                    ClassRuntime::PyArgparse
                }
                PyLibraryClass::Completed => ClassRuntime::PyProcess,
                PyLibraryClass::TemporaryDirectory => ClassRuntime::PyTemporary,
            },
            Self::PyTuple => ClassRuntime::PyTuple,
            Self::PyFrozenSet => ClassRuntime::PyFrozenSet,
            Self::PyDictView => ClassRuntime::PyDictView,
            Self::Response => ClassRuntime::Response,
            Self::Request => ClassRuntime::Request,
            Self::EventEmitter => ClassRuntime::EventEmitter,
            Self::SqliteDatabase | Self::SqliteStatement => ClassRuntime::Sqlite,
            Self::HttpServer | Self::IncomingMessage | Self::ServerResponse => {
                ClassRuntime::HttpServer
            }
            Self::UrlSearchParams => ClassRuntime::UrlSearchParams,
            Self::Date => ClassRuntime::Date,
            Self::Url => ClassRuntime::Url,
            Self::Error => ClassRuntime::Error,
            Self::AbortController | Self::AbortSignal => ClassRuntime::Abort,
            Self::CryptoKey => ClassRuntime::CryptoKey,
            Self::HostConstructor => ClassRuntime::HostConstructor,
            Self::FormData => ClassRuntime::FormData,
            Self::TextEncoder => ClassRuntime::TextEncoder,
            Self::TextDecoder => ClassRuntime::TextDecoder,
            Self::DateTimeFormat => ClassRuntime::DateTimeFormat,
            Self::TypedArray | Self::ArrayBuffer => ClassRuntime::ByteArray,
            Self::DataView => ClassRuntime::DataView,
            Self::NodeHash => ClassRuntime::NodeHash,
            Self::RegExp => ClassRuntime::RegExp,
            Self::Map
            | Self::Match
            | Self::MatchGroups
            | Self::MatchFnResult
            | Self::Set
            | Self::ReadableStream
            | Self::Blob
            | Self::File => ClassRuntime::Carried,
        }
    }

    /// The string parameters a listener for `event` receives, when this class
    /// publishes a known schema for it.
    ///
    /// A plain `EventEmitter`'s events are open — any name, any listener
    /// signature — which is the dynamic boundary its listener store is built
    /// on. A MODELED class is different: `IncomingMessage` emits exactly the
    /// events `node:http` documents, and `data` always carries one chunk while
    /// `end` always carries nothing. That is static knowledge, so the source's
    /// own listener keeps a real parameter type (`(chunk: string) => void`)
    /// instead of taking an erased value and coercing it by hand. Only the
    /// registration adapter still erases, and it is the boundary either way.
    ///
    /// `None` means "no schema" and the listener stays erased, which is the
    /// answer for every event of a plain emitter and for the events of a
    /// modeled class whose payload is not a string (`error` carries an error
    /// object; nothing reads it yet, so nothing claims to know its shape).
    #[must_use]
    pub fn event_listener_string_params(self, event: &str) -> Option<usize> {
        match (self, event) {
            (Self::IncomingMessage, "data") => Some(1),
            (Self::IncomingMessage, "end" | "close") => Some(0),
            _ => None,
        }
    }
}

/// Reserved synthetic class name for a `RegExp` match result value.
///
/// The name is not writable in user TypeScript (double-underscore prefix), so
/// it never collides with a source class; it exists only to carry the concrete
/// match shape through the internal type system.
pub const MATCH_CLASS_NAME: &str = "__SmeltMatch";

/// Synthetic class name of a host constructor read as a value
/// ([`StdlibClass::HostConstructor`]).
pub const HOST_CONSTRUCTOR_CLASS_NAME: &str = "__SmeltHostConstructor";

/// Reserved synthetic class name for `matchResult.groups` named-group access.
pub const MATCH_GROUPS_CLASS_NAME: &str = "__SmeltMatchGroups";

/// Reserved synthetic class name of a Python exception value, the type the
/// Python frontend gives every exception (see [`StdlibClass::PyException`]).
pub const PY_EXCEPTION_CLASS_NAME: &str = "__SmeltPyException";

/// Reserved synthetic class name of a Python exception's `args` (see
/// [`StdlibClass::PyExceptionArgs`]).
pub const PY_EXCEPTION_ARGS_CLASS_NAME: &str = "__SmeltPyExceptionArgs";

/// Reserved synthetic class name of a Python `StopIteration`'s `value` (see
/// [`StdlibClass::PyExceptionValue`]).
pub const PY_EXCEPTION_VALUE_CLASS_NAME: &str = "__SmeltPyExceptionValue";

/// Reserved synthetic class name of a Python exception class held as a value
/// (see [`StdlibClass::PyExceptionClass`]).
pub const PY_EXCEPTION_TYPE_CLASS_NAME: &str = "__SmeltPyExceptionClass";

/// Reserved synthetic class name of what holds the `__context__` of a Python
/// exception (see [`StdlibClass::PyExceptionContext`]).
pub const PY_EXCEPTION_CONTEXT_CLASS_NAME: &str = "__SmeltPyExceptionContext";

/// Reserved synthetic class name of the traceback of a Python exception (see
/// [`StdlibClass::PyTraceback`]).
pub const PY_TRACEBACK_CLASS_NAME: &str = "__SmeltPyTraceback";

/// Reserved synthetic class name of a Python `collections.deque` (see
/// [`StdlibClass::PyDeque`]).
pub const PY_DEQUE_CLASS_NAME: &str = "__SmeltPyDeque";

/// Reserved synthetic class name of a Python `collections.Counter` (see
/// [`StdlibClass::PyCounter`]).
pub const PY_COUNTER_CLASS_NAME: &str = "__SmeltPyCounter";

/// Reserved synthetic class name of a Python `collections.defaultdict` (see
/// [`StdlibClass::PyDefaultDict`]).
pub const PY_DEFAULT_DICT_CLASS_NAME: &str = "__SmeltPyDefaultDict";

/// Reserved synthetic class name of a Python `collections.OrderedDict` (see
/// [`StdlibClass::PyOrderedDict`]).
pub const PY_ORDERED_DICT_CLASS_NAME: &str = "__SmeltPyOrderedDict";

/// Reserved synthetic class name of a Python `range` (see
/// [`StdlibClass::PyRange`]).
pub const PY_RANGE_CLASS_NAME: &str = "__SmeltPyRange";
/// Reserved synthetic class name of a Python `range` that a program holds (see
/// [`StdlibClass::PyRangeObject`]).
pub const PY_RANGE_OBJECT_CLASS_NAME: &str = "__SmeltPyRangeObject";
/// Reserved synthetic class name of a Python tuple of any length (see
/// [`StdlibClass::PyTuple`]).
pub const PY_TUPLE_CLASS_NAME: &str = "__SmeltPyTuple";
/// Reserved synthetic class name of a Python `frozenset` (see
/// [`StdlibClass::PyFrozenSet`]).
pub const PY_FROZEN_SET_CLASS_NAME: &str = "__SmeltPyFrozenSet";
/// Reserved synthetic class name of `d.keys()` (see [`StdlibClass::PyDictView`]).
pub const PY_DICT_KEYS_CLASS_NAME: &str = "__SmeltPyDictKeys";
/// Reserved synthetic class name of `d.values()` (see [`StdlibClass::PyDictView`]).
pub const PY_DICT_VALUES_CLASS_NAME: &str = "__SmeltPyDictValues";
/// Reserved synthetic class name of `d.items()` (see [`StdlibClass::PyDictView`]).
pub const PY_DICT_ITEMS_CLASS_NAME: &str = "__SmeltPyDictItems";

/// Whether an instance of the Python library class `name` cannot be hashed.
/// A frozen set can, and a view of values is the object it is.
#[must_use]
pub fn is_unhashable_py_class(name: &str) -> bool {
    matches!(
        name,
        PY_DEQUE_CLASS_NAME
            | PY_COUNTER_CLASS_NAME
            | PY_DEFAULT_DICT_CLASS_NAME
            | PY_ORDERED_DICT_CLASS_NAME
            | PY_DICT_KEYS_CLASS_NAME
            | PY_DICT_ITEMS_CLASS_NAME
    )
}

/// `Array.prototype` methods that READ an array without mutating it.
///
/// A regex match result (`exec` / `String.prototype.match`) IS a JavaScript
/// array: it answers every array method. Smelt models the match as the concrete
/// `SmeltMatch` value (so `index`, `input` and `groups` stay typed) and lowers
/// array methods called on it against its array VIEW, a `string | undefined`
/// list. The view is a copy of the numbered groups, which is exact for the
/// methods listed here because none of them writes to its receiver; the
/// mutating methods (`push`, `sort`, `splice`, `fill`, ...) are deliberately
/// absent so a write to a match is never silently applied to a detached copy.
pub const ARRAY_NON_MUTATING_METHODS: &[&str] = &[
    "at",
    "concat",
    "entries",
    "every",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flat",
    "flatMap",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "keys",
    "lastIndexOf",
    "map",
    "reduce",
    "reduceRight",
    "slice",
    "some",
    "toReversed",
    "toSorted",
    "toSpliced",
    "values",
    "with",
];

/// Return whether `name` is an `Array.prototype` method that never mutates
/// its receiver (see [`ARRAY_NON_MUTATING_METHODS`]).
#[must_use]
pub fn is_array_non_mutating_method(name: &str) -> bool {
    ARRAY_NON_MUTATING_METHODS.contains(&name)
}

/// Return the stdlib class modeled by a TypeScript class type name.
///
/// Codegen consults this instead of comparing class symbol names inline so
/// stdlib class identities stay in one registry.
#[must_use]
pub fn typescript_stdlib_class(name: &str) -> Option<StdlibClass> {
    match name {
        "Date" => Some(StdlibClass::Date),
        "Headers" => Some(StdlibClass::Headers),
        "Map" => Some(StdlibClass::Map),
        MATCH_CLASS_NAME => Some(StdlibClass::Match),
        HOST_CONSTRUCTOR_CLASS_NAME => Some(StdlibClass::HostConstructor),
        MATCH_GROUPS_CLASS_NAME => Some(StdlibClass::MatchGroups),
        PY_EXCEPTION_CLASS_NAME => Some(StdlibClass::PyException),
        PY_EXCEPTION_ARGS_CLASS_NAME => Some(StdlibClass::PyExceptionArgs),
        PY_EXCEPTION_VALUE_CLASS_NAME => Some(StdlibClass::PyExceptionValue),
        PY_EXCEPTION_TYPE_CLASS_NAME => Some(StdlibClass::PyExceptionClass),
        PY_EXCEPTION_CONTEXT_CLASS_NAME => Some(StdlibClass::PyExceptionContext),
        PY_TRACEBACK_CLASS_NAME => Some(StdlibClass::PyTraceback),
        PY_DEQUE_CLASS_NAME => Some(StdlibClass::PyDeque),
        PY_COUNTER_CLASS_NAME => Some(StdlibClass::PyCounter),
        PY_DEFAULT_DICT_CLASS_NAME => Some(StdlibClass::PyDefaultDict),
        PY_ORDERED_DICT_CLASS_NAME => Some(StdlibClass::PyOrderedDict),
        PY_RANGE_CLASS_NAME => Some(StdlibClass::PyRange),
        PY_RANGE_OBJECT_CLASS_NAME => Some(StdlibClass::PyRangeObject),
        PY_TUPLE_CLASS_NAME => Some(StdlibClass::PyTuple),
        PY_FROZEN_SET_CLASS_NAME => Some(StdlibClass::PyFrozenSet),
        PY_DICT_KEYS_CLASS_NAME | PY_DICT_VALUES_CLASS_NAME | PY_DICT_ITEMS_CLASS_NAME => {
            Some(StdlibClass::PyDictView)
        }
        "MatchFnResult" => Some(StdlibClass::MatchFnResult),
        "RegExp" => Some(StdlibClass::RegExp),
        "Set" => Some(StdlibClass::Set),
        "URLSearchParams" => Some(StdlibClass::UrlSearchParams),
        "URL" => Some(StdlibClass::Url),
        "Response" => Some(StdlibClass::Response),
        "Request" => Some(StdlibClass::Request),
        "EventEmitter" => Some(StdlibClass::EventEmitter),
        // The `node:http` names as the module exports them, so a source that
        // annotates its handler (`(req: IncomingMessage, res: ServerResponse)`)
        // resolves to the same modeled classes the untyped handler is given.
        // A user class of the same name shadows these, as it does for every
        // other entry here.
        "Server" => Some(StdlibClass::HttpServer),
        "IncomingMessage" => Some(StdlibClass::IncomingMessage),
        "ServerResponse" => Some(StdlibClass::ServerResponse),
        // `node:sqlite`, under the names the module exports.
        "DatabaseSync" => Some(StdlibClass::SqliteDatabase),
        "StatementSync" => Some(StdlibClass::SqliteStatement),
        "FormData" => Some(StdlibClass::FormData),
        "ReadableStream" => Some(StdlibClass::ReadableStream),
        "TextEncoder" => Some(StdlibClass::TextEncoder),
        "TextDecoder" => Some(StdlibClass::TextDecoder),
        "Intl.DateTimeFormat" => Some(StdlibClass::DateTimeFormat),
        // `node:crypto`'s hasher, under the name the module exports it as
        // (`import type { Hash } from 'node:crypto'`). A user class of the same
        // name shadows it, as for every other entry here.
        "Hash" => Some(StdlibClass::NodeHash),
        // The eleven typed-array views are ONE modeled class, keyed off the
        // shared registry rather than eleven arms here, so the construction
        // side, the annotation side and codegen's Rust-type side cannot
        // disagree about which spellings are the family.
        _ if is_typed_array_class_name(name) => Some(StdlibClass::TypedArray),
        "ArrayBuffer" | "SharedArrayBuffer" => Some(StdlibClass::ArrayBuffer),
        "DataView" => Some(StdlibClass::DataView),
        "CryptoKey" => Some(StdlibClass::CryptoKey),
        _ if crate::is_error_class_name(name) => Some(StdlibClass::Error),
        "AbortController" => Some(StdlibClass::AbortController),
        "AbortSignal" => Some(StdlibClass::AbortSignal),
        "Blob" => Some(StdlibClass::Blob),
        "File" => Some(StdlibClass::File),
        _ => py_library_class_of_symbol(name).map(|row| StdlibClass::PyLibrary(row.class)),
    }
}

/// The JavaScript typed-array view constructor names, in a stable order.
///
/// These are the eleven `TypedArray` element-view classes (`Uint8Array`,
/// `Int8Array`, ..., `BigInt64Array`, `BigUint64Array`). Each has a full
/// [`crate::host_object`] registry entry — its own identity marker, spec tag, and
/// element type — and this shared name list is the single source of truth every
/// frontend/codegen site consults to decide whether a constructor / bare
/// identifier / `instanceof` target names a typed array. Keeping the set here —
/// rather than re-spelling the `matches!(...)` arm in each site — stops the
/// construction side, the value-resolution side, and the `instanceof` side from
/// drifting apart.
pub const TYPED_ARRAY_CLASS_NAMES: [&str; 11] = [
    "Int8Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "Int16Array",
    "Uint16Array",
    "Int32Array",
    "Uint32Array",
    "Float32Array",
    "Float64Array",
    "BigInt64Array",
    "BigUint64Array",
];

/// Return whether a class name is one of the JavaScript typed-array views.
///
/// Consulted by the TypeScript frontend (constructor lowering, bare-value
/// resolution, `instanceof` targeting) and codegen so the eleven typed-array
/// names are recognized from one place. `BigInt64Array` / `BigUint64Array` are
/// included even though their elements are `BigInt` values: they are eight-byte
/// integer views like any other, and Smelt models a JavaScript `BigInt` as a
/// number, so they share both the recognizer and the element codec with the
/// numeric views.
#[must_use]
pub fn is_typed_array_class_name(name: &str) -> bool {
    TYPED_ARRAY_CLASS_NAMES.contains(&name)
}

/// The members every ordinary object inherits from `Object.prototype`.
///
/// `'k' in value` walks the prototype chain, so for any object value these
/// names answer `true` whatever its own shape: `'toString' in {}` is `true`.
pub const OBJECT_PROTOTYPE_MEMBERS: &[&str] = &[
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
    "__proto__",
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
];

/// Return whether a name is inherited from `Object.prototype`.
#[must_use]
pub fn is_object_prototype_member(name: &str) -> bool {
    OBJECT_PROTOTYPE_MEMBERS.contains(&name)
}

/// The WHATWG `Body` mixin members a `Request` and a `Response` share.
const BODY_MIXIN_MEMBERS: &[&str] = &[
    "body",
    "bodyUsed",
    "arrayBuffer",
    "blob",
    "bytes",
    "formData",
    "json",
    "text",
];

/// The members of an iterable pair collection (`Headers`, `URLSearchParams`,
/// `FormData`) that its spec interface declares for iteration.
const PAIR_ITERABLE_MEMBERS: &[&str] = &["entries", "forEach", "keys", "values"];

/// Whether `'member' in value` holds for an instance of a modeled host class.
///
/// JavaScript's `in` walks the prototype chain, so the answer is the class's
/// whole instance surface as its specification declares it (data properties,
/// accessors and prototype methods), plus the `Object.prototype` members
/// every object inherits. It is a property of the CLASS, independent of which
/// members Smelt's runtime implements, so `'headers' in request` is `true`
/// and `'raw' in request` is `false` for every `Request`.
///
/// `name` is the class as the program spells it: a `Buffer` is a typed array with
/// members of its own.
///
/// `None` for a class whose surface is not listed here: the caller must not
/// guess, and keeps its existing (runtime or conservative) answer.
#[must_use]
pub fn stdlib_class_instance_has_property(
    class: StdlibClass,
    name: &str,
    member: &str,
) -> Option<bool> {
    let own = stdlib_class_instance_members(class)?;
    Some(
        own.iter().any(|members| members.contains(&member))
            || (name == "Buffer" && BUFFER_MEMBERS.contains(&member))
            || is_object_prototype_member(member),
    )
}

/// Whether each instance of the host class spelled `name` has `member`. `false` for a
/// class whose members are not listed.
#[must_use]
pub fn host_class_has_member(name: &str, member: &str) -> bool {
    let class = if name == "Buffer" {
        Some(StdlibClass::TypedArray)
    } else {
        typescript_stdlib_class(name)
    };
    class.and_then(|host| stdlib_class_instance_has_property(host, name, member)) == Some(true)
}

/// The runtime block a [`StdlibClass`] needs in the generated crate
/// ([`StdlibClass::runtime`]). Not `#[non_exhaustive]`: the backend matches it
/// exhaustively, so a new block is wired there before it compiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "the backend matches every block exhaustively, so a new one cannot be skipped there"
)]
pub enum ClassRuntime {
    /// No block of its own: what it needs comes with the types that hold it
    /// (the carrier, the containers).
    Carried,
    /// WHATWG `Headers`.
    Headers,
    /// The Python exception hierarchy.
    PyException,
    /// The exception a Python exception was raised while handling.
    PyExceptionContext,
    /// The values `__exit__` gets with a Python exception: its class and its
    /// traceback.
    PyExceptionClass,
    /// Python's `collections` containers (`deque`, `Counter`, `defaultdict`,
    /// `OrderedDict`).
    PyCollections,
    /// The numbers of a Python `range` a loop walks.
    PyRange,
    /// A Python `range` that a program holds.
    PyRangeObject,
    /// Python's `bytes`.
    PyBytes,
    /// Python's `pathlib.Path`.
    PyPath,
    /// The text files Python's `open` answers.
    PyFile,
    /// The binary files Python's `open` answers, which read `bytes`.
    PyBinaryFile,
    /// Python's `re.Pattern` and `re.Match`.
    PyRe,
    /// Python's `argparse.ArgumentParser`.
    PyArgparse,
    /// Python's `subprocess.CompletedProcess`.
    PyProcess,
    /// Python's `tempfile.TemporaryDirectory`.
    PyTemporary,
    /// A Python tuple of any length (`*args`, `tuple[T, ...]`).
    PyTuple,
    /// Python's `frozenset`.
    PyFrozenSet,
    /// A view of a Python dictionary.
    PyDictView,
    /// WHATWG `Response`.
    Response,
    /// WHATWG `Request`.
    Request,
    /// `node:events` `EventEmitter`.
    EventEmitter,
    /// The SQLite binding.
    Sqlite,
    /// `node:http` servers, requests and responses.
    HttpServer,
    /// WHATWG `URLSearchParams`.
    UrlSearchParams,
    /// JavaScript `Date`.
    Date,
    /// WHATWG `URL`.
    Url,
    /// The error classes of the language.
    Error,
    /// `AbortController` and `AbortSignal`.
    Abort,
    /// Web Crypto `CryptoKey`.
    CryptoKey,
    /// A host constructor value.
    HostConstructor,
    /// WHATWG `FormData`.
    FormData,
    /// WHATWG `TextEncoder`.
    TextEncoder,
    /// WHATWG `TextDecoder`.
    TextDecoder,
    /// ECMA-402 `Intl.DateTimeFormat`.
    DateTimeFormat,
    /// Typed arrays and `ArrayBuffer`.
    ByteArray,
    /// `DataView`, over the byte-array block.
    DataView,
    /// `node:crypto` hashes.
    NodeHash,
    /// `RegExp`, through the regex engine dependency.
    RegExp,
}

/// The primitive type of a modeled host data property; see
/// [`host_data_property`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HostPrimitive {
    /// A JavaScript `number` (`f64`).
    Number,
    /// A JavaScript `boolean`.
    Bool,
    /// A JavaScript `string`.
    String,
    /// A value of the host class of this name.
    Class(&'static str),
}

/// How a modeled host class's primitive-valued data property is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct HostDataProperty {
    /// The property's type.
    pub ty: HostPrimitive,
    /// The runtime type's zero-argument accessor that answers it
    /// (`status()` on `SmeltResponse`).
    pub accessor: &'static str,
}

/// The modeled read of `class.member` when it is a primitive-valued data
/// property of a modeled host class, or `None`.
///
/// These properties are computed by the runtime type rather than stored as
/// struct fields, so every reader of one — the direct read, an optional chain
/// (`res?.status`), a union arm — must type it by this table and render it
/// through the accessor, never as a field. One table so the frontend's type and
/// the emitter's rendering cannot disagree.
///
/// `ReadableStream.locked` is modeled because Smelt's body handle exposes no
/// reader API (`getReader` is a blocker), so the only way a modeled stream gets
/// a reader is being consumed (`text()`, `json()`, ...): within the model a
/// stream is locked exactly when its body was used, which is what Node reports
/// for a consumed body (`await r.text(); r.body.locked === true`).
#[must_use]
pub fn host_data_property(class: StdlibClass, member: &str) -> Option<HostDataProperty> {
    use HostPrimitive::{Bool, Class, Number, String};
    // Both spellings of a camel-case member: the source name, and the Rust
    // field rendering a lowered member symbol may carry (`status_text`).
    let (ty, accessor) = match (class, member) {
        (StdlibClass::Response, "status") => (Number, "status"),
        (StdlibClass::Response, "ok") => (Bool, "ok"),
        (StdlibClass::Response, "statusText" | "status_text") => (String, "status_text"),
        (StdlibClass::Response | StdlibClass::Request, "bodyUsed" | "body_used") => {
            (Bool, "body_used")
        }
        (StdlibClass::Request, "url") => (String, "url"),
        (StdlibClass::Request, "method") => (String, "method"),
        (StdlibClass::ReadableStream, "locked") => (Bool, "locked"),
        (StdlibClass::HostConstructor | StdlibClass::Error, "name") => (String, "name"),
        (StdlibClass::Error, "message") => (String, "message"),
        (StdlibClass::AbortController, "signal") => (Class("AbortSignal"), "signal"),
        (StdlibClass::AbortSignal, "aborted") => (Bool, "aborted"),
        _ => return None,
    };
    Some(HostDataProperty { ty, accessor })
}

/// `Request`'s own members (the `Body` mixin is listed separately).
const REQUEST_MEMBERS: &[&str] = &[
    "method",
    "url",
    "headers",
    "destination",
    "referrer",
    "referrerPolicy",
    "mode",
    "credentials",
    "cache",
    "redirect",
    "integrity",
    "keepalive",
    "isReloadNavigation",
    "isHistoryNavigation",
    "signal",
    "duplex",
    "clone",
];

/// `Response`'s own members (the `Body` mixin is listed separately).
const RESPONSE_MEMBERS: &[&str] = &[
    "type",
    "url",
    "redirected",
    "status",
    "ok",
    "statusText",
    "headers",
    "clone",
];

/// `Blob`'s members; `File` adds its own three.
const BLOB_MEMBERS: &[&str] = &[
    "size",
    "type",
    "arrayBuffer",
    "bytes",
    "slice",
    "stream",
    "text",
];

/// What a typed array inherits from its prototypes.
const TYPED_ARRAY_MEMBERS: &[&str] = &[
    "BYTES_PER_ELEMENT",
    "at",
    "buffer",
    "byteLength",
    "byteOffset",
    "copyWithin",
    "entries",
    "every",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "forEach",
    "includes",
    "indexOf",
    "join",
    "keys",
    "lastIndexOf",
    "length",
    "map",
    "reduce",
    "reduceRight",
    "reverse",
    "set",
    "slice",
    "some",
    "sort",
    "subarray",
    "toLocaleString",
    "toReversed",
    "toSorted",
    "toString",
    "values",
    "with",
];

/// What a `Buffer` has beside the members of a typed array.
const BUFFER_MEMBERS: &[&str] = &[
    "asciiSlice",
    "asciiWrite",
    "base64Slice",
    "base64Write",
    "base64urlSlice",
    "base64urlWrite",
    "compare",
    "copy",
    "equals",
    "hexSlice",
    "hexWrite",
    "inspect",
    "latin1Slice",
    "latin1Write",
    "offset",
    "parent",
    "readBigInt64BE",
    "readBigInt64LE",
    "readBigUInt64BE",
    "readBigUInt64LE",
    "readBigUint64BE",
    "readBigUint64LE",
    "readDoubleBE",
    "readDoubleLE",
    "readFloatBE",
    "readFloatLE",
    "readInt16BE",
    "readInt16LE",
    "readInt32BE",
    "readInt32LE",
    "readInt8",
    "readIntBE",
    "readIntLE",
    "readUInt16BE",
    "readUInt16LE",
    "readUInt32BE",
    "readUInt32LE",
    "readUInt8",
    "readUIntBE",
    "readUIntLE",
    "readUint16BE",
    "readUint16LE",
    "readUint32BE",
    "readUint32LE",
    "readUint8",
    "readUintBE",
    "readUintLE",
    "swap16",
    "swap32",
    "swap64",
    "toJSON",
    "ucs2Slice",
    "ucs2Write",
    "utf8Slice",
    "utf8Write",
    "write",
    "writeBigInt64BE",
    "writeBigInt64LE",
    "writeBigUInt64BE",
    "writeBigUInt64LE",
    "writeBigUint64BE",
    "writeBigUint64LE",
    "writeDoubleBE",
    "writeDoubleLE",
    "writeFloatBE",
    "writeFloatLE",
    "writeInt16BE",
    "writeInt16LE",
    "writeInt32BE",
    "writeInt32LE",
    "writeInt8",
    "writeIntBE",
    "writeIntLE",
    "writeUInt16BE",
    "writeUInt16LE",
    "writeUInt32BE",
    "writeUInt32LE",
    "writeUInt8",
    "writeUIntBE",
    "writeUIntLE",
    "writeUint16BE",
    "writeUint16LE",
    "writeUint32BE",
    "writeUint32LE",
    "writeUint8",
    "writeUintBE",
    "writeUintLE",
];

/// A class surface: several member lists, read as their union.
type MemberLists = &'static [&'static [&'static str]];

/// The spec member lists of a modeled host class, or `None` when not listed.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only the classes with a listed surface answer; every other (and any future) class must answer `None`"
)]
const fn stdlib_class_instance_members(class: StdlibClass) -> Option<MemberLists> {
    Some(match class {
        StdlibClass::Request => &[REQUEST_MEMBERS, BODY_MIXIN_MEMBERS],
        StdlibClass::Response => &[RESPONSE_MEMBERS, BODY_MIXIN_MEMBERS],
        StdlibClass::Headers => &[
            &["append", "delete", "get", "getSetCookie", "has", "set"],
            PAIR_ITERABLE_MEMBERS,
        ],
        StdlibClass::FormData => &[
            &["append", "delete", "get", "getAll", "has", "set"],
            PAIR_ITERABLE_MEMBERS,
        ],
        StdlibClass::UrlSearchParams => &[
            &[
                "size", "append", "delete", "get", "getAll", "has", "set", "sort", "toString",
            ],
            PAIR_ITERABLE_MEMBERS,
        ],
        StdlibClass::Url => &[&[
            "href",
            "origin",
            "protocol",
            "username",
            "password",
            "host",
            "hostname",
            "port",
            "pathname",
            "search",
            "searchParams",
            "hash",
            "toString",
            "toJSON",
        ]],
        StdlibClass::Blob => &[BLOB_MEMBERS],
        StdlibClass::File => &[
            BLOB_MEMBERS,
            &["name", "lastModified", "webkitRelativePath"],
        ],
        StdlibClass::TextEncoder => &[&["encoding", "encode", "encodeInto"]],
        StdlibClass::TextDecoder => &[&["encoding", "fatal", "ignoreBOM", "decode"]],
        StdlibClass::DateTimeFormat => &[&[
            "format",
            "formatToParts",
            "formatRange",
            "formatRangeToParts",
            "resolvedOptions",
        ]],
        StdlibClass::NodeHash => &[&["update", "digest", "copy"]],
        StdlibClass::TypedArray => &[TYPED_ARRAY_MEMBERS],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `in` over a host instance answers the class's spec surface plus the
    /// inherited `Object.prototype` members, and nothing else.
    #[test]
    fn host_instance_in_answers_the_spec_surface() {
        assert_eq!(
            stdlib_class_instance_has_property(StdlibClass::Request, "Request", "headers"),
            Some(true)
        );
        assert_eq!(
            stdlib_class_instance_has_property(StdlibClass::Request, "Request", "json"),
            Some(true)
        );
        assert_eq!(
            stdlib_class_instance_has_property(StdlibClass::Request, "Request", "toString"),
            Some(true)
        );
        assert_eq!(
            stdlib_class_instance_has_property(StdlibClass::Request, "Request", "raw"),
            Some(false)
        );
        assert_eq!(
            stdlib_class_instance_has_property(StdlibClass::Response, "Response", "status"),
            Some(true)
        );
        assert_eq!(
            stdlib_class_instance_has_property(StdlibClass::Headers, "Headers", "status"),
            Some(false)
        );
        assert_eq!(
            stdlib_class_instance_has_property(StdlibClass::Date, "Date", "getTime"),
            None
        );
    }

    /// Array read methods are recognized; mutating methods never are, so a
    /// write to a match's detached array view cannot be lowered silently.
    #[test]
    fn array_non_mutating_methods_exclude_writes() {
        for name in ["indexOf", "slice", "map", "join", "includes", "forEach"] {
            assert!(is_array_non_mutating_method(name), "{name}");
        }
        for name in [
            "push",
            "pop",
            "shift",
            "unshift",
            "sort",
            "reverse",
            "splice",
            "fill",
            "copyWithin",
            "length",
        ] {
            assert!(!is_array_non_mutating_method(name), "{name}");
        }
    }

    /// Exact stdlib class names resolve to their registry identity.
    #[test]
    fn recognizes_stdlib_class_names() {
        assert_eq!(typescript_stdlib_class("Date"), Some(StdlibClass::Date));
        assert_eq!(
            typescript_stdlib_class("Headers"),
            Some(StdlibClass::Headers)
        );
        assert_eq!(typescript_stdlib_class("Map"), Some(StdlibClass::Map));
        assert_eq!(
            typescript_stdlib_class(MATCH_CLASS_NAME),
            Some(StdlibClass::Match)
        );
        assert_eq!(
            typescript_stdlib_class(MATCH_GROUPS_CLASS_NAME),
            Some(StdlibClass::MatchGroups)
        );
        assert_eq!(
            typescript_stdlib_class("MatchFnResult"),
            Some(StdlibClass::MatchFnResult)
        );
        assert_eq!(typescript_stdlib_class("RegExp"), Some(StdlibClass::RegExp));
        assert_eq!(typescript_stdlib_class("Set"), Some(StdlibClass::Set));
        assert_eq!(
            typescript_stdlib_class("URLSearchParams"),
            Some(StdlibClass::UrlSearchParams)
        );
        assert_eq!(typescript_stdlib_class("URL"), Some(StdlibClass::Url));
    }

    /// User class names never resolve to a stdlib identity.
    #[test]
    fn rejects_user_class_names() {
        for name in ["Regexp", "RegExpLike", "Dates", "HashMap", "MyClass"] {
            assert_eq!(typescript_stdlib_class(name), None);
        }
    }

    /// Every typed-array view constructor is recognized, including the `BigInt`
    /// views, while plain `Array` and lookalikes are not.
    #[test]
    fn recognizes_typed_array_class_names() {
        for name in TYPED_ARRAY_CLASS_NAMES {
            assert!(
                is_typed_array_class_name(name),
                "expected `{name}` to be recognized as a typed array"
            );
        }
        assert!(is_typed_array_class_name("BigUint64Array"));
        for name in [
            "Array",
            "Uint8",
            "TypedArray",
            "Float16Array",
            "MyUint8Array",
        ] {
            assert!(
                !is_typed_array_class_name(name),
                "did not expect `{name}` to be recognized as a typed array"
            );
        }
    }
}

/// What a member of a `RegExp` value holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegExpMember {
    /// `source` and `flags`, strings.
    Text,
    /// A flag, read as a boolean.
    Flag,
    /// `lastIndex`, a number.
    LastIndex,
}

/// The `RegExp` member `name` names, in its source or its Rust spelling.
#[must_use]
pub fn regexp_member(name: &str) -> Option<RegExpMember> {
    match name {
        "source" | "flags" => Some(RegExpMember::Text),
        "global" | "ignoreCase" | "ignore_case" | "multiline" | "sticky" | "unicode" | "dotAll"
        | "dot_all" | "hasIndices" | "has_indices" | "unicodeSets" | "unicode_sets" => {
            Some(RegExpMember::Flag)
        }
        "lastIndex" | "last_index" => Some(RegExpMember::LastIndex),
        _ => None,
    }
}

/// A built-in `instanceof` answers by a rule of its own, not by the marker probe
/// every other host object shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceOfRule {
    /// `Array`: a list or tuple.
    Array,
    /// `ArrayBuffer`.
    ArrayBuffer,
    /// `Blob`, which a `File` also is.
    Blob,
    /// `Error`, whose subclasses carry their name in the same marker.
    Error,
    /// `File`, a blob that has a name.
    File,
    /// `Map`.
    Map,
    /// `Number`, the boxed primitive.
    Number,
    /// `Promise`.
    Promise,
    /// `Set`.
    Set,
}

/// The rule `value instanceof <class_name>` answers by, if it has its own.
#[must_use]
pub fn instance_of_rule(class_name: &str) -> Option<InstanceOfRule> {
    match class_name {
        "Array" => Some(InstanceOfRule::Array),
        "ArrayBuffer" => Some(InstanceOfRule::ArrayBuffer),
        "Blob" => Some(InstanceOfRule::Blob),
        "Error" => Some(InstanceOfRule::Error),
        "File" => Some(InstanceOfRule::File),
        "Map" => Some(InstanceOfRule::Map),
        "Number" => Some(InstanceOfRule::Number),
        "Promise" => Some(InstanceOfRule::Promise),
        "Set" => Some(InstanceOfRule::Set),
        _ => None,
    }
}

/// The class a host class is also an instance of: a `File` is a `Blob`.
#[must_use]
pub fn host_class_parent(class_name: &str) -> Option<&'static str> {
    (class_name == "File").then_some("Blob")
}

/// Whether `class_name` is `DataView`, the typed-array family's one class with no
/// element kind.
#[must_use]
pub fn is_data_view_class(class_name: &str) -> bool {
    class_name == "DataView"
}

/// The identity marker of a class its own runtime subsystem stamps, rather than
/// the host-object registry.
#[must_use]
pub fn subsystem_instance_marker(class_name: &str) -> Option<&'static str> {
    use crate::runtime_symbols::markers::{SMELT_DATE, SMELT_MAP, SMELT_REGEXP, SMELT_SET};
    match class_name {
        "Date" => Some(SMELT_DATE),
        "RegExp" => Some(SMELT_REGEXP),
        "Map" => Some(SMELT_MAP),
        "Set" => Some(SMELT_SET),
        _ => None,
    }
}
