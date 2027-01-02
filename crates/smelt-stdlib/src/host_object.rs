//! Canonical registry for host-object identities.
//!
//! Several JavaScript host builtins and boxed primitive wrappers — `ArrayBuffer`,
//! `DataView`, `WeakMap`, `WeakSet`, `SharedArrayBuffer`, `File`, `Blob`,
//! `DOMException`, and the boxed `Number`/`Boolean`/`String`/`Symbol` wrappers —
//! have no useful structural shape that source code reads. They are constructed
//! and then only tested with `value instanceof X` (the `isWeakMap`/`isArrayBuffer`
//! family and the deep-clone dispatch). Their identity is known *statically* at
//! the construction site.
//!
//! Rather than let each host type invent its own `__smelt_<marker>` string in the
//! frontend construction path, the `instanceof` codegen path, and the runtime
//! for-in / structural-equality helpers independently, this module is the single
//! source of truth for that identity. All three consumers read from
//! [`HOST_OBJECTS`] so the construct side, the `instanceof` side, and the runtime
//! host-marker registry can never drift apart.
//!
//! This is deliberately *not* a general dynamic boundary: each entry is a concrete
//! host identity with a known constructor. Genuine `unknown`/interop values still
//! flow through the tagged dynamic ABI; this registry only names the host objects
//! whose identity Smelt can resolve ahead of time.

/// How a host object relates to raw byte storage.
///
/// JavaScript splits the binary-data host objects into *storage* — an
/// `ArrayBuffer`/`SharedArrayBuffer` that owns bytes — and *views* over storage
/// (`DataView`, the typed arrays, and Node's `Buffer`). The distinction is
/// observable: `ArrayBuffer.isView(x)` answers `true` only for a view, and
/// es-toolkit's `isTypedArray` is exactly `ArrayBuffer.isView(x) && !(x
/// instanceof DataView)`.
///
/// Both roles are *byte-backed*: their modeled records carry a `bytes` list, so
/// `slice`/`subarray`, `byteLength`, and indexed element reads/writes all resolve
/// against real storage rather than answering `undefined`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ByteBufferRole {
    /// Owns the bytes (`ArrayBuffer`, `SharedArrayBuffer`).
    ///
    /// `ArrayBuffer.isView` is `false` for these.
    Storage,
    /// A view over bytes (`DataView`, Node `Buffer`).
    ///
    /// `ArrayBuffer.isView` is `true` for these.
    View,
}

/// The element type a typed-array view reads out of its byte storage.
///
/// A JavaScript typed array is *bytes plus an element type*: the same eight bytes
/// are two `Float32Array` elements, one `Float64Array` element, or eight
/// `Uint8Array` elements, and the same byte `0xff` reads as `255` through a
/// `Uint8Array` and `-1` through an `Int8Array`. Modeling the views without the
/// element type is what made every one of them report
/// `Object.prototype.toString` tag `[object Array]` with the *byte* count as its
/// `length`.
///
/// This enum is the real element typing: [`Self::byte_width`] gives the stride
/// that turns a byte count into an element count, and the runtime byte-buffer
/// prelude derives its little-endian decode/encode pair from the variant. It is
/// deliberately a closed set — the eleven views JavaScript defines — so a view's
/// identity is resolved statically at its construction site rather than guessed
/// from a value at runtime.
// Deliberately exhaustive (no `#[non_exhaustive]`): JavaScript defines exactly
// these eleven element types, and the codegen crate matches on the variant to
// derive its decode/encode pair — a wildcard arm there would silently emit a
// byte-wide codec for a newly added width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[expect(
    clippy::exhaustive_enums,
    reason = "closed set of the eleven JavaScript typed-array element types; codegen matches every variant without a wildcard so a new width cannot silently get a wrong codec"
)]
pub enum TypedArrayElement {
    /// Signed 8-bit integer (`Int8Array`).
    Int8,
    /// Unsigned 8-bit integer (`Uint8Array`, Node `Buffer`).
    Uint8,
    /// Unsigned 8-bit integer with saturating (not wrapping) writes
    /// (`Uint8ClampedArray`).
    Uint8Clamped,
    /// Signed 16-bit integer (`Int16Array`).
    Int16,
    /// Unsigned 16-bit integer (`Uint16Array`).
    Uint16,
    /// Signed 32-bit integer (`Int32Array`).
    Int32,
    /// Unsigned 32-bit integer (`Uint32Array`).
    Uint32,
    /// IEEE-754 single-precision float (`Float32Array`).
    Float32,
    /// IEEE-754 double-precision float (`Float64Array`).
    Float64,
    /// Signed 64-bit integer (`BigInt64Array`).
    BigInt64,
    /// Unsigned 64-bit integer (`BigUint64Array`).
    BigUint64,
}

impl TypedArrayElement {
    /// Bytes one element occupies — the view's `BYTES_PER_ELEMENT`.
    ///
    /// This is the stride that separates a typed array's `byteLength` from its
    /// `length`: a `Float64Array` over eight bytes has one element, a
    /// `Uint8Array` over the same eight bytes has eight.
    #[must_use]
    pub const fn byte_width(self) -> usize {
        match self {
            Self::Int8 | Self::Uint8 | Self::Uint8Clamped => 1,
            Self::Int16 | Self::Uint16 => 2,
            Self::Int32 | Self::Uint32 | Self::Float32 => 4,
            Self::Float64 | Self::BigInt64 | Self::BigUint64 => 8,
        }
    }

    /// Whether this element is a JavaScript `bigint` (`BigInt64Array`,
    /// `BigUint64Array`, `getBigInt64`): its reads answer a bigint, and its
    /// writes take one and keep its low 64 bits.
    #[must_use]
    pub const fn is_bigint(self) -> bool {
        matches!(self, Self::BigInt64 | Self::BigUint64)
    }

    /// Whether `DataView` has a `get`/`set` accessor pair for this element.
    ///
    /// True for every element type but `Uint8Clamped`: clamping is a WRITE
    /// POLICY of the `Uint8ClampedArray` view, not a width, so `DataView` —
    /// which chooses a width per call and has no view identity to carry a
    /// policy — has no `getUint8Clamped`. The exclusion lives here rather than
    /// at the dispatch site so the accessor rule stays derived from the
    /// element table.
    #[must_use]
    pub const fn has_data_view_accessor(self) -> bool {
        !matches!(self, Self::Uint8Clamped)
    }

    /// This element's CamelCase name: `Int8`, `Float64`, `BigUint64`.
    ///
    /// One spelling, two consumers: it is the view class's name minus the
    /// `Array` (`Int16Array`), which is also the suffix `DataView`'s accessors
    /// carry (`getInt16`), and it is the variant name the generated
    /// `SmeltTypedArrayKind` enum uses. Deriving all three from here is what
    /// keeps a dispatch site, an accessor rule and an emitted enum from naming
    /// the same element differently.
    #[must_use]
    pub const fn element_name(self) -> &'static str {
        match self {
            Self::Int8 => "Int8",
            Self::Uint8 => "Uint8",
            Self::Uint8Clamped => "Uint8Clamped",
            Self::Int16 => "Int16",
            Self::Uint16 => "Uint16",
            Self::Int32 => "Int32",
            Self::Uint32 => "Uint32",
            Self::Float32 => "Float32",
            Self::Float64 => "Float64",
            Self::BigInt64 => "BigInt64",
            Self::BigUint64 => "BigUint64",
        }
    }

    /// Every element type, in table order.
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::Int8,
            Self::Uint8,
            Self::Uint8Clamped,
            Self::Int16,
            Self::Uint16,
            Self::Int32,
            Self::Uint32,
            Self::Float32,
            Self::Float64,
            Self::BigInt64,
            Self::BigUint64,
        ]
    }

    /// A stable lowercase tag naming this element type.
    ///
    /// The generated runtime dispatches its decode/encode on this string, so the
    /// emitter and the emitted code share one spelling rather than each
    /// re-deriving one from the variant.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Int8 => "int8",
            Self::Uint8 => "uint8",
            Self::Uint8Clamped => "uint8clamped",
            Self::Int16 => "int16",
            Self::Uint16 => "uint16",
            Self::Int32 => "int32",
            Self::Uint32 => "uint32",
            Self::Float32 => "float32",
            Self::Float64 => "float64",
            Self::BigInt64 => "bigint64",
            Self::BigUint64 => "biguint64",
        }
    }
}

/// What kind of host identity an entry is; the flags this replaces could be
/// combined in ways no entry means (a boxed wrapper with bytes, a typed-array
/// element on an identity-only object).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HostKind {
    /// Identity only: a record carrying the marker is the whole value
    /// (`new WeakMap()` has nothing a bare marker record fails to answer).
    Identity,
    /// A boxed primitive wrapper (`new Number(1)`).
    ///
    /// Boxed wrappers are distinct from the same-named coercion calls
    /// (`Number(x)`), which lower to primitive values. The wrapper object has
    /// `typeof === "object"`, so the runtime `typeof` narrowing must miss it
    /// while `instanceof` still resolves through the marker.
    Boxed,
    /// Backed by bytes.
    Bytes {
        /// Storage (owns bytes) or view (reads someone's bytes).
        role: ByteBufferRole,
        /// The element type this view reads out of its bytes, for the typed
        /// arrays.
        ///
        /// `Some` for the eleven typed-array views and for Node's `Buffer` (a
        /// `Uint8Array` subclass). `None` for `ArrayBuffer`/`SharedArrayBuffer`,
        /// which own bytes without interpreting them, and for `DataView`, whose
        /// element type is chosen per `getFloat32`/`setInt16`/... call rather
        /// than by the view.
        ///
        /// A `Some` entry is what makes `length` the element count, an indexed
        /// read decode at the right width and signedness, and
        /// `new Float32Array(arrayBuffer)` see two elements where
        /// `new Uint8Array(arrayBuffer)` sees eight.
        element: Option<TypedArrayElement>,
    },
    /// The record's METHODS are bound by a runtime helper rather than being
    /// members of the record itself.
    ///
    /// The marker record is only the identity half and a subsystem owns the
    /// behaviour — `AbortController`'s `abort()` and `AbortSignal`'s
    /// `addEventListener` are bound by `smelt_abort_method` when the field is
    /// READ, not stored in the record. Such an identity must never be built
    /// reflectively from its class name alone (`new (proto.constructor)()`,
    /// which es-toolkit's `clone` uses): the record would answer `instanceof`
    /// correctly and then have no state for any of those methods to act on.
    /// [`reflectively_constructible`] is that question.
    HelperBacked,
}

impl HostKind {
    /// The byte storage role, for a byte-backed kind.
    #[must_use]
    pub const fn byte_buffer_role(self) -> Option<ByteBufferRole> {
        match self {
            Self::Bytes { role, .. } => Some(role),
            Self::Identity | Self::Boxed | Self::HelperBacked => None,
        }
    }
}

/// A single host-object identity: the JavaScript constructor name, the dedicated
/// identity marker key stamped onto the constructed record, and what kind of
/// identity it is.
///
/// The `marker` is the `__smelt_<name>` key that gives the constructed record its
/// distinct identity. `instanceof` resolves through this key, and the runtime
/// for-in / `Object.keys` filters hide records carrying it so a host object never
/// leaks its internal marker keys as enumerable properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct HostObject {
    /// The JavaScript constructor / class name (`"WeakMap"`, `"ArrayBuffer"`).
    pub class_name: &'static str,
    /// The dedicated identity marker key (`"__smelt_weakmap"`).
    pub marker: &'static str,
    /// The `Object.prototype.toString.call(x)` body for this identity.
    ///
    /// Defaults to `class_name`, which is right for every host object whose
    /// constructor name *is* its spec tag. Node's `Buffer` is the exception: it
    /// subclasses `Uint8Array`, so the platform reports `[object Uint8Array]`,
    /// and es-toolkit's equality/clone tag dispatch depends on that (its
    /// `isEqualWith` comments "Buffers are also treated as `[object Uint8Array]`s"
    /// and routes them through the typed-array arm).
    pub to_string_tag: &'static str,
    /// What kind of identity this is; the single source of truth for whether
    /// it is boxed, byte-backed (and with which element type) or helper-backed.
    pub kind: HostKind,
    /// `kind.byte_buffer_role()`, kept as a field for existing readers.
    ///
    /// Always equal to [`HostKind::byte_buffer_role`] of [`Self::kind`]: the
    /// only constructor ([`entry`]) derives it, and the struct is
    /// `#[non_exhaustive]`, so no other crate can build an inconsistent one.
    pub byte_buffer: Option<ByteBufferRole>,
    /// The builtin class this one directly extends on the prototype chain.
    ///
    /// `new File(..) instanceof Blob` and `new DOMException() instanceof Error`
    /// are both `true` in JavaScript; this field is the one statement of those
    /// edges, read through [`builtin_base_class`].
    pub base: Option<&'static str>,
}

impl HostObject {
    /// Whether this identity is a boxed primitive wrapper (see [`HostKind::Boxed`]).
    #[must_use]
    pub const fn is_boxed_primitive(&self) -> bool {
        matches!(self.kind, HostKind::Boxed)
    }

    /// The fixed element type of a typed-array view (see [`HostKind::Bytes`]).
    #[must_use]
    pub const fn element(&self) -> Option<TypedArrayElement> {
        match self.kind {
            HostKind::Bytes { element, .. } => element,
            HostKind::Identity | HostKind::Boxed | HostKind::HelperBacked => None,
        }
    }

    /// Whether a runtime helper owns the record's methods (see
    /// [`HostKind::HelperBacked`]).
    #[must_use]
    pub const fn helper_backed_methods(&self) -> bool {
        matches!(self.kind, HostKind::HelperBacked)
    }

    /// This entry with `base` as its direct prototype-chain parent.
    const fn extending(self, base: &'static str) -> Self {
        Self {
            base: Some(base),
            ..self
        }
    }
}

/// The one registry-entry constructor; derives the `byte_buffer` projection.
const fn entry(
    class_name: &'static str,
    marker: &'static str,
    to_string_tag: &'static str,
    kind: HostKind,
) -> HostObject {
    HostObject {
        class_name,
        marker,
        to_string_tag,
        kind,
        byte_buffer: kind.byte_buffer_role(),
        base: None,
    }
}

/// Concise constructor for an identity-only registry entry.
const fn host(class_name: &'static str, marker: &'static str) -> HostObject {
    entry(class_name, marker, class_name, HostKind::Identity)
}

/// Concise constructor for a byte-backed host-object registry entry.
///
/// `to_string_tag` is spelled out because the byte-buffer family is exactly where
/// constructor name and spec tag come apart (Node `Buffer` reports
/// `[object Uint8Array]`).
const fn byte_buffer(
    class_name: &'static str,
    marker: &'static str,
    to_string_tag: &'static str,
    role: ByteBufferRole,
    element: Option<TypedArrayElement>,
) -> HostObject {
    entry(
        class_name,
        marker,
        to_string_tag,
        HostKind::Bytes { role, element },
    )
}

/// Concise constructor for one of the eleven typed-array view registry entries.
///
/// Every typed array is a [`ByteBufferRole::View`] whose spec tag *is* its
/// constructor name (`[object Float32Array]`), so the only thing that varies
/// between them is the element type — which is exactly the distinction the old
/// shared-numeric-list model erased.
const fn typed_array(
    class_name: &'static str,
    marker: &'static str,
    element: TypedArrayElement,
) -> HostObject {
    byte_buffer(
        class_name,
        marker,
        class_name,
        ByteBufferRole::View,
        Some(element),
    )
}

/// Concise constructor for a boxed-primitive-wrapper registry entry.
const fn boxed(class_name: &'static str, marker: &'static str) -> HostObject {
    entry(class_name, marker, class_name, HostKind::Boxed)
}

/// Concise constructor for an identity whose METHODS a subsystem owns.
///
/// See [`HostKind::HelperBacked`]. The record is the identity half only, so it
/// belongs in this registry — `instanceof`, the spec tag and the enumeration
/// filters all want it — while reflective construction from the class name
/// alone must not stand in for the surface.
const fn helper_backed(class_name: &'static str, marker: &'static str) -> HostObject {
    entry(class_name, marker, class_name, HostKind::HelperBacked)
}

/// Host constructors a program reads the output of and Smelt has no model for.
///
/// Constructing one is a blocker rather than a marker-only host object, because
/// the value would be consulted for behaviour Smelt does not provide.
pub const UNMODELED_HOST_CONSTRUCTORS: &[&str] = &["Intl.RelativeTimeFormat"];

/// Ambient namespace objects whose unclaimed member calls are blockers.
///
/// Every modeled member call of these is claimed by a rule of its own; what
/// reaches the end of the call dispatch has no host behaviour behind it.
pub const UNMODELED_CALL_NAMESPACES: &[&str] = &["Intl", "process"];

/// The canonical set of host objects whose identity Smelt models with a dedicated
/// marker record.
///
/// Ordering is irrelevant; lookups are by `class_name` or `marker`. Adding a new
/// host identity here automatically wires it into the frontend construction
/// helper, the `instanceof` lowering, and the runtime host-marker registry.
pub const HOST_OBJECTS: &[HostObject] = &[
    // `AbortController` and `AbortSignal`. As registry entries, their internal keys
    // (`__smelt_abortcontroller`, `__smelt_abort_listeners`) stay hidden from
    // `for...in`, where Node shows no own keys at all, and
    // `helper_backed_methods` keeps reflective construction from building a signal
    // with no listener list.
    helper_backed("AbortController", "__smelt_abortcontroller"),
    helper_backed("AbortSignal", "__smelt_abortsignal"),
    byte_buffer(
        "ArrayBuffer",
        "__smelt_arraybuffer",
        "ArrayBuffer",
        ByteBufferRole::Storage,
        None,
    ),
    byte_buffer(
        "SharedArrayBuffer",
        "__smelt_sharedarraybuffer",
        "SharedArrayBuffer",
        ByteBufferRole::Storage,
        None,
    ),
    // The eleven `TypedArray` views. Each is a real *view identity*: its own
    // marker (so `Object.prototype.toString` reports `[object Float32Array]` and
    // two views over the same buffer are distinguishable), `ByteBufferRole::View`
    // (so `ArrayBuffer.isView`/`isTypedArray` answer `true`), and its own element
    // type (so `length` is the element count and an indexed read decodes at the
    // right width and signedness). Before these entries existed all eleven shared
    // one `Vec<f64>`, which reported tag `[object Array]` and the *byte* count as
    // `length` — indistinguishable from each other and from a plain `number[]`.
    typed_array("Int8Array", "__smelt_int8array", TypedArrayElement::Int8),
    typed_array("Uint8Array", "__smelt_uint8array", TypedArrayElement::Uint8),
    typed_array(
        "Uint8ClampedArray",
        "__smelt_uint8clampedarray",
        TypedArrayElement::Uint8Clamped,
    ),
    typed_array("Int16Array", "__smelt_int16array", TypedArrayElement::Int16),
    typed_array(
        "Uint16Array",
        "__smelt_uint16array",
        TypedArrayElement::Uint16,
    ),
    typed_array("Int32Array", "__smelt_int32array", TypedArrayElement::Int32),
    typed_array(
        "Uint32Array",
        "__smelt_uint32array",
        TypedArrayElement::Uint32,
    ),
    typed_array(
        "Float32Array",
        "__smelt_float32array",
        TypedArrayElement::Float32,
    ),
    typed_array(
        "Float64Array",
        "__smelt_float64array",
        TypedArrayElement::Float64,
    ),
    typed_array(
        "BigInt64Array",
        "__smelt_bigint64array",
        TypedArrayElement::BigInt64,
    ),
    typed_array(
        "BigUint64Array",
        "__smelt_biguint64array",
        TypedArrayElement::BigUint64,
    ),
    // Node's `Buffer` byte-buffer host object. es-toolkit constructs it
    // (`Buffer.from`/`Buffer.alloc`/`Buffer.concat`) and inspects it via
    // `Buffer.isBuffer(x)` / `value instanceof Buffer`, both of which resolve
    // through this marker (see `buffer_constructor_expression` and
    // `instance_of_expr`). Modeled as a concrete byte-buffer record rather than
    // a shapeless dynamic value. `Buffer` subclasses `Uint8Array`, so its spec
    // tag is `[object Uint8Array]`, not `[object Buffer]`.
    byte_buffer(
        "Buffer",
        "__smelt_buffer",
        "Uint8Array",
        ByteBufferRole::View,
        Some(TypedArrayElement::Uint8),
    )
    .extending("Uint8Array"),
    // `DataView` is byte-addressed on purpose: its element type is chosen per
    // `getFloat32`/`setInt16`/... call, not by the view, so it has no single
    // element type and its `length` is its byte length.
    byte_buffer(
        "DataView",
        "__smelt_dataview",
        "DataView",
        ByteBufferRole::View,
        None,
    ),
    host("WeakMap", "__smelt_weakmap"),
    host("WeakSet", "__smelt_weakset"),
    host("File", "__smelt_file").extending("Blob"),
    host("Blob", "__smelt_blob"),
    // The concrete fetch types. Unlike the marker-only entries above, these have
    // real generated runtime types (`SmeltHeaders`, `SmeltUrlSearchParams`) and
    // their structural surface IS read — through typed methods, not through the
    // record. They are registered here for what happens at the erased boundary:
    // the marker is what makes the internal `entries` slot non-enumerable in
    // `for...in` (a real header list enumerates nothing) and what `instanceof`
    // resolves through. Their construction never takes the marker-only path.
    host("Headers", "__smelt_headers"),
    host("URLSearchParams", "__smelt_urlsearchparams"),
    host("URL", "__smelt_url"),
    host("CryptoKey", "__smelt_crypto_key"),
    // `Request` and `Response` have real runtime types
    // (`SmeltRequest`/`SmeltResponse`). The marker still does two jobs —
    // `instanceof` resolves through it and `isPlainObject(new Request('...'))` is
    // `false` because of it — and it is stamped by the type's own erasure adapter
    // rather than by a marker-record constructor, so the concrete value is what
    // the program holds and the record exists only at the boundary.
    host("Request", "__smelt_request"),
    host("Response", "__smelt_response"),
    // The six modeled classes whose state is NOT a record: the text codecs, the
    // `node:events` emitter, and the three `node:http` types. They were the last
    // modeled classes with no registry marker, and the consequence was that
    // erasing one went through the generic struct path — which stamps
    // `__smelt_class` and reads DECLARED FIELDS, of which a prelude type has
    // none — so the erased value carried no identity and `instanceof` on it
    // could not be answered at all. `instance_of_expr` folded it to `false` and
    // silently deleted the branch until round 10 turned that into a blocker;
    // these entries are what retire it.
    //
    // Their state is closures, cells and a tokio shutdown sender, so unlike
    // `Headers` or `Blob` they cannot be REBUILT from a record. Their erasure
    // therefore retains the live value in the erased record's own origin slot
    // (`smelt_with_host_origin`), and `SmeltFromUnknown` hands back that same object —
    // which is what JavaScript erasure does anyway: `const x: unknown = emitter`
    // must reach the same listener list.
    host("TextEncoder", "__smelt_textencoder"),
    host("TextDecoder", "__smelt_textdecoder"),
    host("EventEmitter", "__smelt_eventemitter"),
    host("Server", "__smelt_httpserver"),
    host("IncomingMessage", "__smelt_incomingmessage"),
    host("ServerResponse", "__smelt_serverresponse"),
    host("FormData", "__smelt_formdata"),
    // `node:sqlite`: a connection and a compiled statement, retained live
    // through the origin slot like the `node:http` types above.
    host("DatabaseSync", "__smelt_databasesync"),
    host("StatementSync", "__smelt_statementsync"),
    // `ReadableStream` is identity-only: its stream surface is not modeled yet
    // (a named blocker). It is here for identity only -- `Object.prototype.toString`
    // tags it, `instanceof` resolves through it, and `JSON.stringify` answers `{}`
    // because a host object has no own enumerable properties.
    // `reflected_construct_kind` excludes it, so no dynamic `new ReadableStream()`
    // builds a record that would pretend to have stream methods.
    host("ReadableStream", "__smelt_readablestream"),
    host("DOMException", "__smelt_domexception").extending("Error"),
    // ECMA-402 `Intl` namespace constructors. Source code constructs these only
    // to probe host identity (`isPlainObject(new Intl.Locale('en')) === false`);
    // none of their structural surface is read, so each is a marker-only host
    // object keyed by its full qualified path (the construction site is always
    // `new Intl.<Constructor>(...)`). `Intl.DateTimeFormat` has a runtime type of its
    // own, and the one in `UNMODELED_HOST_CONSTRUCTORS` has none yet.
    host("Intl.Collator", "__smelt_intl_collator"),
    host("Intl.DateTimeFormat", "__smelt_intl_datetimeformat"),
    host("Intl.DisplayNames", "__smelt_intl_displaynames"),
    host("Intl.DurationFormat", "__smelt_intl_durationformat"),
    host("Intl.ListFormat", "__smelt_intl_listformat"),
    host("Intl.Locale", "__smelt_intl_locale"),
    host("Intl.NumberFormat", "__smelt_intl_numberformat"),
    host("Intl.PluralRules", "__smelt_intl_pluralrules"),
    host("Intl.Segmenter", "__smelt_intl_segmenter"),
    boxed("Number", "__smelt_number"),
    boxed("Boolean", "__smelt_boolean"),
    boxed("String", "__smelt_string"),
    boxed("Symbol", "__smelt_symbol"),
];

/// The builtin class `class_name` directly extends on the prototype chain.
///
/// Every ECMAScript error class but `Error` itself extends `Error`; a host object
/// answers its registry edge ([`HostObject::base`]). `None` is a root, or a name
/// that is no builtin.
#[must_use]
pub fn builtin_base_class(class_name: &str) -> Option<&'static str> {
    if let Some(entry) = host_object_by_class(class_name) {
        return entry.base;
    }
    (class_name != "Error" && crate::is_error_class_name(class_name)).then_some("Error")
}

/// Whether the builtin `class_name` is `ancestor` or has it on its prototype chain.
#[must_use]
pub fn builtin_class_extends(class_name: &str, ancestor: &str) -> bool {
    let mut current = Some(class_name);
    while let Some(name) = current {
        if name == ancestor {
            return true;
        }
        current = builtin_base_class(name);
    }
    false
}

/// The identity markers of the host objects that strictly extend `class_name`.
///
/// An erased `DOMException` keeps only its own marker, so `value instanceof
/// Error` has to accept that marker as well as the error brand.
pub fn host_markers_extending(class_name: &str) -> impl Iterator<Item = &'static str> + '_ {
    HOST_OBJECTS
        .iter()
        .filter(move |entry| {
            entry.class_name != class_name && builtin_class_extends(entry.class_name, class_name)
        })
        .map(|entry| entry.marker)
}

/// Whether `marker` is the identity marker of a boxed primitive wrapper.
#[must_use]
pub fn is_boxed_primitive_marker(marker: &str) -> bool {
    HOST_OBJECTS
        .iter()
        .any(|entry| entry.is_boxed_primitive() && entry.marker == marker)
}

/// Look up the host-object identity for a JavaScript constructor name.
///
/// Returns `None` for names that are not modeled host objects so callers can fall
/// through to their existing user-class / stdlib dispatch.
#[must_use]
pub fn host_object_by_class(class_name: &str) -> Option<&'static HostObject> {
    HOST_OBJECTS
        .iter()
        .find(|entry| entry.class_name == class_name)
}

/// Return the identity marker key for a modeled host constructor, or `None`.
///
/// Thin convenience over [`host_object_by_class`] for callers that only need the
/// marker string.
#[must_use]
pub fn host_object_marker(class_name: &str) -> Option<&'static str> {
    host_object_by_class(class_name).map(|entry| entry.marker)
}

/// Return whether `new (proto.constructor)()` may build this identity's record.
///
/// Reflective construction has only a class NAME to work from, so for a host
/// class it builds a record carrying that class's marker. That is right for an
/// identity-only host object and wrong for one whose behaviour a subsystem owns
/// (see [`HostKind::HelperBacked`]): the record would answer
/// `instanceof` and then have no state behind any of its methods.
///
/// Answers `true` for a name that is not in this registry at all, so a caller
/// deciding about some other kind of class is unaffected.
#[must_use]
pub fn reflectively_constructible(class_name: &str) -> bool {
    host_object_by_class(class_name).is_none_or(|host_entry| !host_entry.helper_backed_methods())
}

/// Every host-object identity marker key, for the runtime host-marker registry.
///
/// The generated runtime uses this to hide host records from `for-in` /
/// `Object.keys` enumeration. It intentionally excludes markers owned by other
/// subsystems (dates, errors, regexps, namespaces) which the runtime tracks
/// through their own dedicated helpers. Abort controller and abort signal
/// identities are host-object entries and are yielded here.
pub fn host_object_markers() -> impl Iterator<Item = &'static str> {
    HOST_OBJECTS.iter().map(|entry| entry.marker)
}

/// Every byte-backed host object, with its byte-storage role.
///
/// Consumers: the runtime byte-buffer helpers (`slice`/`subarray`, indexed
/// element access, `ArrayBuffer.isView`) and the frontend construction sites that
/// stamp a `bytes` list onto the record. Driving all of them from this one
/// iterator is what keeps "which markers have bytes" from being restated per
/// call site.
pub fn byte_buffer_host_objects() -> impl Iterator<Item = (&'static str, ByteBufferRole)> {
    HOST_OBJECTS.iter().filter_map(|host_entry| {
        host_entry
            .kind
            .byte_buffer_role()
            .map(|role| (host_entry.marker, role))
    })
}

/// Return the byte-storage role of a host constructor, or `None` when the host
/// object has no byte surface.
#[must_use]
pub fn byte_buffer_role(class_name: &str) -> Option<ByteBufferRole> {
    host_object_by_class(class_name).and_then(|host_entry| host_entry.kind.byte_buffer_role())
}

/// Every byte-backed host object that reads its bytes through a fixed element
/// type, as `(marker, element)`.
///
/// This is the table the runtime element codec is generated from: one
/// little-endian decode/encode pair per element type, selected by the record's
/// own marker. Driving it from the registry is what keeps "how wide is a
/// `Float64Array` element" from being restated in the `length` computation, the
/// indexed read, the indexed write, and the constructor.
pub fn typed_array_host_objects() -> impl Iterator<Item = (&'static str, TypedArrayElement)> {
    HOST_OBJECTS.iter().filter_map(|host_entry| {
        host_entry
            .element()
            .map(|element| (host_entry.marker, element))
    })
}

/// Return the fixed element type of a host constructor's view, or `None`.
///
/// `None` covers both the non-byte-backed host objects and the byte-addressed
/// ones (`ArrayBuffer`, `DataView`), whose bytes carry no single element type.
#[must_use]
pub fn typed_array_element(class_name: &str) -> Option<TypedArrayElement> {
    host_object_by_class(class_name).and_then(HostObject::element)
}

/// Resolve a `DataView` accessor name into its direction and element type.
///
/// `Some((true, Float64))` for `"setFloat64"`, `Some((false, Int16))` for
/// `"getInt16"`, `None` for anything else — including `getUint8Clamped`, which
/// `DataView` does not have (see
/// [`TypedArrayElement::has_data_view_accessor`]).
///
/// This is a RULE, not a table of twenty entries: the accessor's name is
/// `get`/`set` plus the element's own spelling, so the element table is the
/// single source of truth and a new element type would get its accessors for
/// free. The dispatch site asks this instead of matching names itself.
#[must_use]
pub fn data_view_accessor(member: &str) -> Option<(bool, TypedArrayElement)> {
    let (write, suffix) = if let Some(suffix) = member.strip_prefix("get") {
        (false, suffix)
    } else {
        (true, member.strip_prefix("set")?)
    };
    TypedArrayElement::all()
        .iter()
        .find(|element| element.has_data_view_accessor() && element.element_name() == suffix)
        .map(|element| (write, *element))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chain reaches every ancestor and only ancestors, through both the
    /// registry edges and the ECMAScript error family.
    #[test]
    fn builtin_chains_follow_the_prototype_edges() {
        assert!(builtin_class_extends("DOMException", "Error"));
        assert!(builtin_class_extends("File", "Blob"));
        assert!(builtin_class_extends("Buffer", "Uint8Array"));
        assert!(builtin_class_extends("TypeError", "Error"));
        assert!(builtin_class_extends("Error", "Error"));
        assert!(!builtin_class_extends("Error", "DOMException"));
        assert!(!builtin_class_extends("Blob", "File"));
        assert!(!builtin_class_extends("TypeError", "RangeError"));
        assert_eq!(
            host_markers_extending("Error").collect::<Vec<_>>(),
            ["__smelt_domexception"]
        );
        assert_eq!(
            host_markers_extending("Blob").collect::<Vec<_>>(),
            ["__smelt_file"]
        );
    }

    /// Every registry marker is a distinct `__smelt_`-prefixed key. Distinctness
    /// is what makes `instanceof X` unambiguous, so a duplicate would silently
    /// collide two host identities.
    #[test]
    fn markers_are_unique_and_prefixed() {
        let mut seen = std::collections::HashSet::new();
        for entry in HOST_OBJECTS {
            assert!(
                entry.marker.starts_with("__smelt_"),
                "marker `{}` for `{}` must be `__smelt_`-prefixed",
                entry.marker,
                entry.class_name,
            );
            assert!(
                seen.insert(entry.marker),
                "duplicate host-object marker `{}`",
                entry.marker,
            );
        }
    }

    /// Class-name lookup and marker lookup agree for every registry entry, so the
    /// construction side (`by_class`) and the runtime registry (`markers`) stay in
    /// lock-step.
    #[test]
    fn lookups_round_trip() {
        for entry in HOST_OBJECTS {
            assert_eq!(host_object_by_class(entry.class_name), Some(entry));
            assert_eq!(host_object_marker(entry.class_name), Some(entry.marker));
        }
        assert_eq!(host_object_by_class("NotAHostObject"), None);
        assert_eq!(host_object_marker("NotAHostObject"), None);
    }

    /// The boxed primitive wrappers are exactly `Number`/`Boolean`/`String`/
    /// `Symbol`. Their objects have `typeof === "object"` so `instanceof` must
    /// resolve through the marker while `typeof` narrowing misses them.
    #[test]
    fn boxed_primitive_wrappers_are_classified() {
        let boxed = HOST_OBJECTS
            .iter()
            .filter(|entry| entry.is_boxed_primitive())
            .map(|entry| entry.class_name)
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(
            boxed,
            ["Number", "Boolean", "String", "Symbol"]
                .into_iter()
                .collect(),
        );
    }

    /// The byte-backed host objects are exactly the binary-data family, split into
    /// the two roles `ArrayBuffer.isView` distinguishes. A regression here would
    /// silently change `isTypedArray`, since es-toolkit defines it as
    /// `ArrayBuffer.isView(x) && !(x instanceof DataView)`.
    /// The `byte_buffer` field is a projection of `kind` for every entry.
    #[test]
    fn byte_buffer_field_projects_the_kind() {
        for entry in HOST_OBJECTS {
            assert_eq!(
                entry.byte_buffer,
                entry.kind.byte_buffer_role(),
                "{}",
                entry.class_name
            );
        }
    }

    #[test]
    fn byte_buffer_roles_are_classified() {
        let mut storage = Vec::new();
        let mut views = Vec::new();
        for entry in HOST_OBJECTS {
            match entry.byte_buffer {
                Some(ByteBufferRole::Storage) => storage.push(entry.class_name),
                Some(ByteBufferRole::View) => views.push(entry.class_name),
                None => {}
            }
        }
        assert_eq!(storage, ["ArrayBuffer", "SharedArrayBuffer"]);
        assert_eq!(
            views,
            [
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
                "Buffer",
                "DataView",
            ],
        );
        assert_eq!(
            byte_buffer_role("ArrayBuffer"),
            Some(ByteBufferRole::Storage)
        );
        assert_eq!(byte_buffer_role("Buffer"), Some(ByteBufferRole::View));
        assert_eq!(byte_buffer_role("Float32Array"), Some(ByteBufferRole::View));
        assert_eq!(byte_buffer_role("WeakMap"), None);
        assert_eq!(byte_buffer_role("NotAHostObject"), None);
        assert_eq!(byte_buffer_host_objects().count(), 15);
    }

    /// Every typed-array view carries its own element type and its own marker, so
    /// two views over the same bytes are distinguishable and each reports the
    /// element count — not the byte count — as its `length`. `Buffer` shares
    /// `Uint8`'s element type because it subclasses `Uint8Array`, while
    /// `ArrayBuffer` and `DataView` stay byte-addressed.
    #[test]
    fn typed_array_views_carry_their_element_type() {
        let elements = typed_array_host_objects().collect::<Vec<_>>();
        assert_eq!(elements.len(), 12, "eleven views plus Node `Buffer`");
        assert_eq!(
            typed_array_element("Float32Array"),
            Some(TypedArrayElement::Float32),
        );
        assert_eq!(
            typed_array_element("Uint8ClampedArray"),
            Some(TypedArrayElement::Uint8Clamped),
        );
        assert_eq!(
            typed_array_element("Buffer"),
            Some(TypedArrayElement::Uint8)
        );
        assert_eq!(typed_array_element("ArrayBuffer"), None);
        assert_eq!(typed_array_element("DataView"), None);
        assert_eq!(typed_array_element("WeakMap"), None);
        // Byte widths are the platform's `BYTES_PER_ELEMENT`; these are what turn
        // a byte count into an element count.
        assert_eq!(TypedArrayElement::Int8.byte_width(), 1);
        assert_eq!(TypedArrayElement::Uint16.byte_width(), 2);
        assert_eq!(TypedArrayElement::Float32.byte_width(), 4);
        assert_eq!(TypedArrayElement::Float64.byte_width(), 8);
        assert_eq!(TypedArrayElement::BigUint64.byte_width(), 8);
        // Element tags are distinct, since the generated codec dispatches on them.
        let tags = elements
            .iter()
            .map(|(_marker, element)| element.tag())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(
            tags.len(),
            11,
            "one tag per element type, `Buffer` reusing `uint8`"
        );
    }

    /// Every typed-array class name in the shared frontend list has a registry
    /// entry, so the construction side, the `instanceof` side, and the runtime
    /// element codec cannot recognize different sets of views.
    #[test]
    fn typed_array_class_names_all_have_registry_entries() {
        for name in crate::TYPED_ARRAY_CLASS_NAMES {
            let entry = host_object_by_class(name)
                .unwrap_or_else(|| panic!("`{name}` must have a host-object registry entry"));
            assert_eq!(entry.byte_buffer, Some(ByteBufferRole::View));
            assert!(
                entry.element().is_some(),
                "`{name}` must carry an element type",
            );
            assert_eq!(entry.to_string_tag, name);
        }
    }

    /// Only Node's `Buffer` reports a spec tag that differs from its constructor
    /// name; every other host identity tags as itself. es-toolkit's `isEqualWith`
    /// and `cloneDeepWith` dispatch on the tag, so `Buffer` reporting
    /// `[object Buffer]` would fall off the end of their `switch` statements.
    #[test]
    fn only_buffer_overrides_its_to_string_tag() {
        for entry in HOST_OBJECTS {
            if entry.class_name == "Buffer" {
                assert_eq!(entry.to_string_tag, "Uint8Array");
            } else {
                assert_eq!(
                    entry.to_string_tag, entry.class_name,
                    "`{}` should tag as itself",
                    entry.class_name,
                );
            }
        }
    }

    /// `host_object_markers` yields the same set the entries carry, so the runtime
    /// for-in filter hides every host record's internal marker key — including the
    /// boxed-primitive markers that previously leaked as enumerable properties.
    #[test]
    fn markers_iterator_covers_boxed_primitives() {
        let markers = host_object_markers().collect::<std::collections::HashSet<_>>();
        for expected in ["__smelt_boolean", "__smelt_string", "__smelt_number"] {
            assert!(
                markers.contains(expected),
                "runtime host-marker set must include `{expected}`",
            );
        }
    }
}
