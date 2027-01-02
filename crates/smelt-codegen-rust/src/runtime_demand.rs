//! What a program demands of the runtime, computed once from its MIR.
//!
//! Every decision that a runtime family is emitted, and every rendering choice
//! that depends on one being there, reads this module's [`RuntimeDemand`]. It is
//! built in two steps:
//!
//! 1. **One complete scan** ([`RuntimeDemand::of`]) walks the type table, the
//!    declarations and every statement and terminator of every function and
//!    closure, recording the facts it sees as root [`Need`]s.
//! 2. **The `requires` graph** ([`REQUIRES`]) closes those roots: a family that
//!    is written against another family declares the edge once, in one table,
//!    and the closure is what the emitter reads.
//!
//! A runtime item that references a family it did not declare surfaces as a
//! compile error in a generated crate (E0425/E0433), which is the failure the
//! table exists to prevent. `undefined_runtime_symbols` in the crate root checks
//! the finished text for exactly that in debug builds.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are shared with the emitter shards"
)]

mod op_needs;

use smelt_hir::{PyEnumData, Step, Type};
use smelt_mir::{
    BasicBlock, Callee, ConsoleArgs, Constant, LocalDecl, LocalId, Mir, Operand, Place, Read,
    Rvalue, Statement, Terminator,
};
use smelt_stdlib::{BackendDependency, ClassRuntime, StdlibClass};

use crate::emitter::object_equality::{MembersEquality, members_equality};
use crate::reachable_types::ReachableTypes;
use crate::stdlib::{
    has_python, module_hash_set_key_safe, regexp_literal, stdlib_class_of_class_symbol,
};

/// Declares [`Need`] and [`Need::ALL`] from one list, so the list of every
/// variant cannot miss one: a variant added to the enum is in `ALL` by
/// construction, which is what the per-need closure test and the bitset bound
/// rely on.
macro_rules! declare_needs {
    ($($(#[$meta:meta])* $variant:ident,)*) => {
        /// A runtime family, or a backend crate, a program can demand.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Need {
            $($(#[$meta])* $variant,)*
        }

        impl Need {
            /// Every need, in declaration order.
            pub(crate) const ALL: &[Self] = &[$(Self::$variant),*];
        }
    };
}

declare_needs! {
    /// The erased `SmeltUnknown` carrier and everything written against it.
    Unknown,
    /// An operation whose answer is erased though nothing has to spell `unknown`:
    /// a dynamic `JSON.parse`, a member read through a bound. The carrier counts
    /// as present in the program (see `FunctionEmitter::find_type_id`).
    ErasedAnswer,
    /// The links that make every adapter of a function that function
    /// (`smelt_link_function_identity`): keyed by the address of the callable,
    /// so they hold no erased value.
    FunctionIdentity,
    /// The question whether a slot still holds the method of its class
    /// (`smelt_is_method`), which a view of an object asks.
    MethodSlots,
    /// The containers whose keys compare by JavaScript's SameValueZero, which
    /// is also how Python finds a function: `SmeltJsMap` and `SmeltJsSet`.
    JsKeyed,
    /// A `Map` whose key may be absent (`Map<Row | undefined, string>`).
    OptionalKeys,
    /// The identity-bearing `SmeltList<T>`.
    SmeltList,
    /// The `smelt_next_object_id` reference-identity counter.
    ObjectIds,
    /// The insertion-ordered primitive-keyed `SmeltPrimSet<T>`.
    PrimSet,
    /// A class whose instances answer `[Symbol.toStringTag]`, which
    /// `Object.prototype.toString` and `console.log` show.
    ClassTags,
    /// A class that extends `Map` or `Set` (`crate::container_classes`).
    ContainerClasses,
    /// Every `Set` of the program is a `SmeltJsSet`, because one of them holds
    /// members of a type parameter ([`a_set_is_generic_over_its_members`]).
    OneSetStorage,
    /// `SmeltSlots`: the ordered entries every Map, Set, dict and record keeps.
    Slots,
    /// The panic route: a throw that cannot propagate a `Result`, and its recovery.
    PanicRoute,
    /// The text of an error's `stack` (`smelt_error_stack`), which an untyped read asks
    /// for and a constructor the emitter writes ([`EMITTED_NEEDS`]).
    ErrorStack,
    /// An error the runtime raises itself, with no thrown value behind it
    /// (`smelt_panic_raise`).
    PanicRaise,
    /// The `TypeError` of a member read on an absent value (`PresentValue`), or
    /// of a record conversion the emitter writes ([`EMITTED_NEEDS`]).
    AbsentRead,
    /// The `TypeError` of a method an erased receiver lacks (`smelt_check_method`).
    MethodCheck,
    /// The `TypeError` of a union value in an arm its target type excludes
    /// (`smelt_throw_union_arm`). Recorded by the emitter when it writes such
    /// an arm ([`EMITTED_NEEDS`]), not by the scan.
    UnionArmExcluded,
    /// A record read at another value type, one object with the record it was
    /// (`SmeltSeenRecord`). Recorded by the emitter when it writes such a
    /// conversion ([`EMITTED_NEEDS`]).
    RecordViews,
    /// `xs.length = n` on a typed list (`smelt_array_length`).
    ListLength,
    /// The walks over a typed list that hold no borrow while a callback runs
    /// (`SmeltList::visit_slots`), recorded by the emitter when it writes one
    /// ([`EMITTED_NEEDS`]): only it knows which walks may keep the borrow.
    ListWalks,
    /// A list of records stored as one array per field (`SmeltColumns`), recorded by the
    /// emitter when it spells one ([`EMITTED_NEEDS`]).
    Columns,
    /// The value of a key read where the `Map` has it (`SmeltJsMap::get_ref`), recorded
    /// by the emitter when it writes one ([`EMITTED_NEEDS`]).
    MapViews,
    /// `list.sort(key=..)` whose key may reach the list, which raises when the
    /// key changed it; recorded like the one above.
    PyListSort,
    /// JavaScript `bigint`.
    BigInt,
    /// `IntoSmeltUnknown`/`SmeltFromUnknown` for tuples of three or more
    /// elements, which only a program with such a tuple type needs.
    WideTuple,
    /// JavaScript `symbol` values and property-key records (`SmeltSymbol`,
    /// `SmeltPropKey`).
    Symbol,
    /// The typed iterator a generator or a built-in iterator is held as, and
    /// the step its `next()` answers with.
    IteratorResult,
    /// Generator bodies, hand-written iterators and asynchronous generators.
    Generator,
    /// The timer queue and promise task queue.
    Timers,
    /// The `{ status, value | reason }` record of `Promise.allSettled`.
    AllSettled,
    /// `ToPrimitive` through an object's own members: the program declares a
    /// `toString`, a `valueOf` or a `[Symbol.toPrimitive]` somewhere.
    ObjectToPrimitive,
    /// A `String`, `Number` or `Boolean` object, which converts to the
    /// primitive it holds: the program constructs one, or boxes a value.
    BoxedPrimitives,
    /// An untyped value read as a number (`smelt_untyped_number`). Recorded by the
    /// emitter when it writes one, like the five below ([`EMITTED_NEEDS`]).
    UntypedNumber,
    /// One read as a text (`smelt_untyped_text`).
    UntypedText,
    /// One read as a typed list (`smelt_untyped_list`).
    UntypedList,
    /// One read as a list of erased items (`smelt_untyped_items`).
    UntypedItems,
    /// A list of functions seen through a live erased array
    /// (`SmeltList::into_live_smelt_unknown_through`).
    CallbackListViews,
    /// One read as a typed dictionary (`smelt_untyped_dictionary`).
    UntypedDictionary,
    /// One read as a dictionary of erased values (`smelt_untyped_entries`).
    UntypedEntries,
    /// An untyped value read as a typed function (`smelt_typed_callable`).
    TypedCallable,
    /// A typed function made an untyped value (`smelt_erase_callable`).
    ErasedCallable,
    /// An untyped value read as an erased function (`smelt_callable_handle_read`).
    CallableHandleRead,
    /// A typed function made an erased one (`smelt_callable_handle_of`).
    CallableHandleOf,
    /// `new Date(y, m, ..)` and `Date.UTC` (`smelt_date_from_parts`).
    DateFromParts,
    /// The text of a date read as a time value (`smelt_date_from_text`).
    DateText,
    /// A time value read as a number (`smelt_time_value`).
    TimeValue,
    /// A member the program gives to the prototype object of a built-in.
    PrototypeMembers,
    /// One that `JSON.stringify` asks, so no value writes itself.
    PrototypeToJson,
    /// `Number.prototype.toLocaleString`.
    NumberLocale,
    /// `Promise.any` and its `AggregateError`.
    PromiseAny,
    /// `Date.now()` override state.
    DateNow,
    /// The `Function.prototype.name` table of typed function values
    /// (`smelt_named_function`), for a program that reads a function's name.
    FunctionNames,
    /// A known closure's `Function.prototype.length`, recorded on the identity
    /// a typed adapter around it shares with it, for a program that reads a
    /// function value's `length` (`function_adapter`). It gates emission
    /// only; the records live in the erased runtime's identity table.
    FunctionLengths,
    /// A call of a function value omits an argument, and some function counts
    /// its own (`emitter::counted_calls`).
    CountedCalls,
    /// `getTimezoneOffset()` override state.
    DateTimezoneOffset,
    /// The process time zone's `LocalTime`/`UTC` conversions, for the
    /// local-time `Date` operations (`smelt_date_local_offset`).
    DateLocalTime,
    /// A Date with an explicit IANA time zone.
    DateTimezoneContext,
    /// The object integrity table (`SMELT_INTEGRITY`): `Object.freeze`,
    /// `seal`, `preventExtensions`, their queries and the write guards.
    ObjectIntegrity,
    /// The local-time `Date` string methods (`smelt_date_local_string`).
    DateLocalString,
    /// `Date.prototype.toUTCString`.
    DateUtcString,
    /// `Intl.DateTimeFormat`, and the date methods with a locale or options (`SmeltDateFormat`).
    DateFormat,
    /// A format whose options the program writes out, which the program's table lists.
    DateFormatListed,
    /// A format whose options the program finds out: the choice of its pattern.
    DateFormatChoice,
    /// `formatRange` and `formatRangeToParts`.
    DateFormatRange,
    /// `formatToParts` and `formatRangeToParts`.
    DateFormatParts,
    /// `resolvedOptions()`.
    DateFormatResolved,
    /// A `toLocaleString` and its like whose format the program finds out, kept for the next date.
    DateFormatKept,
    /// The calendars other than the Gregorian.
    LocaleCalendars,
    /// The reader of language tags.
    LocaleTag,
    /// The names of time zones in a locale.
    LocaleZone,
    /// A time zone as the list of its changes (`SmeltZone`).
    Zones,
    /// The time zones of the tz database.
    ZoneRules,
    /// Time zones whose changes stand in the program.
    WrittenZones,
    /// The name by which `resolvedOptions()` knows a time zone.
    ZoneShown,
    /// A time zone by a name the program finds out.
    ZoneAsked,
    /// The name of the machine's time zone.
    DateZoneId,
    /// The `Date` host class.
    Date,
    /// JavaScript `Math.round`.
    MathRound,
    /// JavaScript `%` of two numbers, asked for by the emitter
    /// ([`EMITTED_NEEDS`]): only it knows which are left to `f64`.
    NumberRemainder,
    /// JavaScript `Math.max`/`Math.min` of two numbers.
    MathExtrema,
    /// The `parseInt`/`parseFloat` prefix parsers.
    ParseNumber,
    /// `smelt_string_to_number`, ECMA-262 `StringToNumber` over a Rust `&str`:
    /// the JavaScript string runtime converts through it, and a Python program
    /// calls it on its own `String`s.
    StringToNumber,
    /// The enums of the program's unions of string literals.
    Variants,
    /// The `JsString` UTF-16 string type and its borrowed `JsStr` view.
    JsString,
    /// `JsNull`, the Rust type of a value typed exactly `null`.
    JsNull,
    /// Python's `repr`, for a container `print` shows.
    PyRepr,
    /// `smelt_erased_pattern_call`: `.match`/`.search` on an erased receiver.
    ErasedPatternCall,
    /// `smelt_held_regexp`: the `RegExp` an erased pattern may hold.
    HeldRegexp,
    /// `smelt_global_regexp`: a `RegExp` that must have the `g` flag.
    GlobalRegexp,
    /// `smelt_js_substitution`: the `$` patterns of a replacement text.
    JsSubstitution,
    /// Mutable closure captures shared through the capture registry.
    SharedCaptures,
    /// `encodeURI` and friends.
    UriEncode,
    /// A throwing URI decoder.
    UriDecode,
    /// `JSON.stringify` with an indent.
    JsonIndent,
    /// `smelt_json_stringify_value`: a `JSON.stringify` typed `string |
    /// undefined` (its value may have no JSON text).
    JsonStringifyValue,
    /// The typed `JSON.stringify` writer (`smelt_json_write_erased`): a
    /// `JSON.stringify` without a replacer, whose value writes itself through
    /// `IntoSmeltUnknown::smelt_json_write`.
    JsonTyped,
    /// The fallible `JSON.parse` adapter.
    JsonParse,
    /// `String.prototype.localeCompare`.
    LocaleCompare,
    /// `Headers`.
    Headers,
    /// `Response`.
    Response,
    /// `Request`.
    Request,
    /// The shared `Request`/`Response` body.
    Body,
    /// A read of a member of a body-holding host value.
    BodyHostMethod,
    /// `FormData`.
    FormData,
    /// `Blob` and `File`.
    Blob,
    /// A host object the console lists by its properties.
    ListedHost,
    /// `URLSearchParams`.
    UrlSearchParams,
    /// `URL`.
    Url,
    /// A value typed `Error`.
    Error,
    /// A value typed `AbortController` or `AbortSignal`.
    Abort,
    /// A throwing `new URL(..)` or `href` write.
    UrlThrowing,
    /// A keyed write in a `try` that may run a setter (`Rvalue::KeyedAccessorSet`).
    GuardedWrite,
    /// A record written at a text key, which may name none of its fields
    /// (`emitter::class_keyed_write`).
    KeptKeys,
    /// A class value that is converted to an interface which views the class.
    ClassSides,
    /// A property the value of a class keeps for a view of the class
    /// (`crate::stray_storage`).
    SideProperties,
    /// A `checked` typed-array view construction, which throws `RangeError`.
    TypedArrayViewChecked,
    /// A string repeated a count of times JavaScript may reject.
    StringRepeatChecked,
    /// A number formatted with a digit count JavaScript may reject.
    NumberFormatChecked,
    /// A string normalized to a form only known at run time.
    StringNormalizeTo,
    /// `TextEncoder`.
    TextEncoder,
    /// `TextDecoder`.
    TextDecoder,
    /// The byte-array family: typed arrays, `ArrayBuffer`, `DataView`.
    ByteArray,
    /// The integer conversion of an element store, shared by the concrete
    /// views and the erased byte records.
    ElementStore,
    /// The `DataView` class.
    DataView,
    /// A fallible `DataView` accessor.
    DataViewAccess,
    /// `crypto.getRandomValues`.
    CryptoRandomValues,
    /// `crypto.subtle.digest`.
    CryptoDigest,
    /// `CryptoKey` and HMAC.
    CryptoKey,
    /// `node:path`.
    NodePath,
    /// `node:crypto` hashing.
    NodeHash,
    /// The bytes of a string under a Node encoding name.
    TextEncoding,
    /// The text Python's `print` writes.
    PyPrint,
    /// The lines of JavaScript's `console`.
    ConsoleLine,
    /// A `console` format string that only the running program knows.
    ConsoleFormat,
    /// An argument of such a call that is no primitive: a directive reads it erased.
    ConsoleFormatObject,
    /// `util.inspect` at the depth a format directive asks for.
    InspectStyles,
    /// Failed writes remembered until the turn of the event loop ends.
    OutputErrors,
    /// Text written to standard output or error as it is.
    StreamWrite,
    /// `process.stdout` and `process.stderr` as values.
    ProcessStream,
    /// `process.env` as a value.
    ProcessEnv,
    /// The global `console` as a value.
    ConsoleObject,
    /// `node:events`.
    EventEmitter,
    /// `node:http`.
    HttpServer,
    /// A fetch-style server built on `node:http`.
    FetchServer,
    /// `node:sqlite`.
    Sqlite,
    /// `atob`/`btoa`.
    Base64,
    /// Python's `/`, `//` and `%` helpers.
    PythonDivision,
    /// Python's raising `d[k]` read.
    PythonDictRead,
    /// Python's raising `xs[i]` read.
    PythonListRead,
    /// Python's `a, b = items` (`smelt_py_unpack`).
    PythonUnpack,
    /// The steps of a loop over a Python `dict` or `set` that raise when it
    /// changed size (`smelt_py_next_position`).
    PyWalk,
    /// The set member or dict key a number held in a union is (`SmeltPyNumberKey`).
    PyNumberKey,
    /// A loop over a collection it does not write.
    SlotWalk,
    /// A raised Python exception, `SmeltPyException`.
    PyException,
    /// The `__context__` of Python exceptions.
    PyExceptionContext,
    /// The class and the traceback of a Python exception as values.
    PyExceptionClass,
    /// Python's coroutines, tasks and event loop.
    PyTask,
    /// Python's arbitrary-precision `int`, `SmeltPyInt`.
    PyInt,
    /// A `bool` held by an `int` slot (`smelt_mir::int_bools`).
    IntBools,
    /// A member of an `IntEnum` held by an `int` slot (`smelt_mir::int_bools`).
    IntMembers,
    /// `==` of a Python value of no static type runs a class's own `__eq__`.
    PyObjectEq,
    /// A Python value of no static type is a dict key or a set member, and
    /// hashes as the object it holds does.
    PyObjectHash,
    /// A Python dict key or set member may be of a type that cannot be hashed.
    PyUnhashable,
    /// The type of such a key has a builtin container in it, which is refused.
    PyUnhashableContainers,
    /// A Python program stores to an item of a list.
    PyListStore,
    /// A Python exception class is nested in another class.
    PyNestedException,
    /// A Python program reads the `__qualname__` of a class known when it runs.
    PyQualifiedName,
    /// A Python value of no static type may be a member of an `IntEnum` or a `StrEnum`, which is
    /// also an `int` (`crate::int_enums`).
    PyIntEnum,
    /// A Python value of no static type may be a named tuple of the program, which is
    /// also a tuple.
    PyNamedTuple,
    /// `!=` of a named tuple or a member of an `IntEnum` whose class writes an `__eq__`,
    /// which the `!=` of the builtin type does not ask.
    PyBuiltinUnequal,
    /// Python's `hash()` of a number, a `str` and a tuple.
    PyHash,
    /// `hash()` of a value of no static type.
    PyHashValue,
    /// Python `str` methods with CPython's own rules (`py_str.rs`).
    PyStrMethods,
    /// The byte offset of a code point of a Python `str` (`py_str.rs`): its
    /// indexing and slicing.
    PyStrPositions,
    /// Python's format-spec mini-language (`py_format.rs`).
    PyFormat,
    /// `text % values` of a value of no static type.
    PyPercent,
    /// `CPython`'s `list.sort` algorithm (`py_sort.rs`).
    PySort,
    /// Python's `collections` containers (`py_collections.rs`).
    PyCollections,
    /// Python's `range` as a loop walks it (`py_range.rs`).
    PyRange,
    /// The text encodings of files and `bytes` (`py_text.rs`).
    PyText,
    /// Python's `bytes` (`py_bytes.rs`).
    PyBytes,
    /// Python's `pathlib.Path` (`py_path.rs`).
    PyPath,
    /// The files Python's `open` answers (`py_file.rs`).
    PyFile,
    /// Python's `re` (`py_re.rs`).
    PyRe,
    /// The characters a text of the program names (`\N{EM DASH}`), for `re`.
    PyCharacterNames,
    /// Python's `os`, and the variables of `sys` but its files (`py_system.rs`).
    PySystem,
    /// `sys.stdin`, `sys.stdout` and `sys.stderr` as files (`py_file.rs`).
    PyStandardFiles,
    /// The status a `SystemExit` ends the program with (`py_system.rs`).
    PyExit,
    /// Python's `argparse` (`py_argparse.rs`).
    PyArgparse,
    /// Python's `subprocess`.
    PyProcess,
    /// Python's `shutil` and the functions of `tempfile` (`py_shutil.rs`).
    PyShutil,
    /// Python's `tempfile.TemporaryDirectory`.
    PyTemporary,
    /// What a Python object that equals only itself has (`smelt_py_handle!`).
    PyHandle,
    /// What an `OSError` of a failed system call tells (`py_exception.rs`).
    PyOsError,
    /// The evaluation of a module code asks for while it runs (`SmeltModule`),
    /// or one start-up waits for (`Mir::has_module_states`).
    ModuleState,
    /// Python's order of two lists.
    ListOrder,
    /// A Python tuple of any length (`py_tuple.rs`).
    PyTuple,
    /// Python's `frozenset` (`py_frozen_set.rs`).
    PyFrozenSet,
    /// A `range` that a program keeps (`py_range.rs`).
    PyRangeObject,
    /// A view of a dictionary that a program keeps (`py_dict_view.rs`).
    PyDictView,
    /// The checks of a Python call bound at run time (`py_call_binding.rs`).
    PyCallBinding,
    /// The calls of a Python function value whose argument count only the run
    /// tells (`py_held_call.rs`).
    PyHeldCall,
    /// The unbounded store of Python's `@functools.cache` (`SmeltPyCache`).
    PyMemo,
    /// A Python value of no static type, `SmeltPyValue`: what an `Any` or an
    /// `object` slot holds.
    PyValue,
    /// Python's arithmetic and ordering on a `SmeltPyValue`
    /// (`py_value_ops.rs`).
    PyValueOps,
    /// The methods of a `SmeltPyValue`, its items and its iteration
    /// (`py_value_methods.rs`).
    PyValueMethods,
    /// A `TypedDict` in a slot of no static type is a `dict` (`py_value.rs`).
    PyTypedDict,
    /// A container can be given a value its static type does not have, through
    /// a name of a wider type, and keeps it (`py_wide.rs`).
    PyWide,
    /// Some generic body asks what only the type argument knows
    /// ([`asks_type_argument`]), so every type parameter carries the
    /// `SmeltPyTyped` bound.
    PyTypedParams,
    /// The bounded store of Python's `@functools.lru_cache(maxsize=n)`
    /// (`SmeltPyLruCache`), over the `lru` crate.
    PyLruCache,
    /// Python's `json.dumps`, whose trait a union of the program implements.
    PyJsonDumps,
    /// Python's typed `json.loads` (`py_json.rs`).
    PyJsonLoads,
    /// `json.dumps(indent=..)`'s layout (`py_json.rs`).
    PyJsonIndent,
    /// `SmeltBinding`, the storage of a source binding that can be read
    /// before its first assignment.
    Binding,
    /// The `ReferenceError` of a JavaScript binding read in its temporal dead zone.
    BindingTdz,
    /// The `UnboundLocalError`/`NameError` of a Python name read unbound.
    BindingPy,
    /// The shared, ordered `SmeltRecord` dict and its property store.
    Record,
    /// A Python program: dicts keep plain insertion order.
    PyDictOrder,
    /// A class read as a value.
    ClassValue,
    /// A class declared in a function that is a new class at each evaluation
    /// (`emitter::statics_frame`): its instances carry their class value.
    EvaluationClasses,
    /// Arrow-valued fields lowered as methods (`MirClass::own_methods`): the
    /// per-instance identity of a method value read and the splice of the
    /// methods into the erased view's own keys. Both live on the erased side,
    /// so the runtime item also needs the carrier (`own_methods & unknown`);
    /// a program that only calls the methods carries neither.
    OwnMethods,
    /// `globalThis` as a value.
    GlobalObject,
    /// A record write through an erased target.
    UnknownAssign,
    /// A run-time `new RegExp(p)`.
    RegExpCompile,
    /// A regex literal, or a `new RegExp` of two literal texts.
    RegexpLiterals,
    /// Vitest mocks and asymmetric matchers.
    VitestMock,
    /// The generated test runner (`crate::test_plan`).
    TestRunner,
    /// The `fast-check` model.
    FastCheck,
    /// `structuredClone` of an erased value.
    StructuredClone,
    /// `structuredClone` of a typed value (`emitter::structured_clone`).
    StructuredCloneTyped,
    /// A `structuredClone` that can throw `DataCloneError`.
    StructuredCloneThrows,
    /// What one `structuredClone` has copied so far (`SmeltCloneMemo`).
    CloneMemo,
    /// A `typeof` the backend lowers.
    Typeof,
    /// `Array.prototype.concat` with a spreadable argument.
    ConcatSpread,
    /// `Object.defineProperty`/`defineProperties`.
    DefineProperties,
    /// `Object.getOwnPropertyDescriptor`.
    PropertyDescriptor,
    /// `Reflect.get` with a receiver.
    ReflectGet,
    /// `Reflect.set`.
    ReflectSet,
    /// `Object.setPrototypeOf`.
    SetPrototypeOf,
    /// A host constructor held as a value (`SmeltHostConstructor`).
    HostConstructor,
    /// A class prototype reached reflectively (`Object.getPrototypeOf`,
    /// `Object.create`, `Object.setPrototypeOf`, `C.prototype`): class
    /// prototypes carry their methods (`class_proto::class_prototype_methods_fn`).
    ClassPrototypeMethods,
    /// The dynamically scoped `this` channel.
    ThisChannel,
    /// A read of that channel.
    ThisRead,
    /// A method taken as a value, which asks its call for the instance.
    MethodReceivers,
    /// Receiver validation for a Promise static read as a callable.
    PromiseReceiver,
    /// JavaScript `[[Construct]]` through a function value.
    Construct,
    /// `instanceof` through a function value.
    InstanceOfValue,
    /// `x instanceof Object` on an erased value (`smelt_instance_of_object`).
    InstanceOfObject,
    /// A reassigned host global.
    HostOverride,
    /// Host values retained in the erased record's origin slot.
    HostOrigins,
    /// Live erased views of typed `Map`s and `Set`s (`smelt_live_container`).
    LiveContainers,
    /// A container whose live view the type that holds it asks for: one inside
    /// another, or a `Set` a generic body erases
    /// (`SmeltErasure`).
    NestedContainers,
    /// The erasure of a value that can hold such a container, recorded by the
    /// emitter when it writes one ([`EMITTED_NEEDS`]): a program that only
    /// stores nested containers carries nothing for them.
    SharedContainers,
    /// Live erased views of typed arrays (`SmeltLiveList`).
    LiveArrays,
    /// Live erased views of typed JavaScript dictionaries (`SmeltLiveDict`):
    /// a `Record<string, V>` handed to an `any`/`unknown` slot is that object.
    LiveDicts,
    /// An erased record that can store a getter as one of its properties
    /// (`smelt_mir::getters::stores_getters`): a read of a property calls it.
    StoredGetters,
    /// Such a record, or a `Proxy`, read as a typed dictionary, which is a live
    /// view of it (`SmeltAccessorObject`).
    AccessorDicts,
    /// An untyped object read as a typed dictionary, in a program that can write such
    /// an object: the two are one (`smelt_as_dictionary`).
    SharedDictionaries,
    /// An untyped name a typed dictionary may be written through
    /// (`emitter::live_view::program_mixes_entries`): given a value its type does not
    /// have, the dictionary becomes a view of an untyped object.
    MixedEntries,
    /// A question about the keys an untyped value has: all of them, or whether one is
    /// there. A class owns its statics and its prototype its methods by name.
    OwnNames,
    /// A typed list converted to an erased-element slot (`unknown[]`, or the
    /// `T[]` of a generic whose `T` stays erased), linked to it rather than
    /// copied (`smelt_list_sync`, `crate::list_links`).
    ListLinks,
    /// The untyped containers handed to a method by an erased call become
    /// views of the typed ones (`crate::class_proto::adoption`).
    ArgumentAliases,
    /// A list converted to a slot whose elements are the same objects at
    /// another record type (a `{ a: number }[]` at `Record<string, number>[]`),
    /// linked to it rather than copied (`into_linked_list`,
    /// `crate::list_links::shares_elements`).
    RecordListLinks,
    /// A list of functions at a slot whose functions have another Rust type,
    /// linked to it (`into_linked_function_list`, `crate::list_links::settle`).
    FunctionListLinks,
    /// A list of a generic class's instance read through a handle at other type
    /// arguments, linked to it (`into_viewed_list`, `crate::class_widening`).
    ViewedLists,
    /// The link itself, whatever the two element types (`smelt_list_sync`).
    LinkedLists,
    /// A record's count of the properties taken from it, which a `for...in`
    /// whose loop may delete reads (`SmeltRecord::removal_count`).
    Removals,
    /// Which absent value the `None` of a type argument is (`SmeltAbsence`,
    /// `emitter::absence_policy`).
    Absences,
    /// A `Set` that can hold both `null` and `undefined`
    /// (`Option<Option<T>>` members), which it tells apart by their layer.
    NestedAbsence,
    /// `IntoSmeltUnknown::smelt_is_nullish`: whether a value of a type
    /// parameter is `null` or `undefined`, for `??` and `== null`.
    NullishTest,
    /// `IntoSmeltUnknown::smelt_is_null`: which of the two it is, for `===`.
    NullTest,
    /// The error of a call's answer that is not what the checker says
    /// (`smelt_refuse_claim`, `Rvalue::ClaimedRead`).
    ClaimedRead,
    /// The check of a linked list before a use of it inside a `try`
    /// (`smelt_list_check`, `Rvalue::ListCheck`).
    ListCheck,
    /// A conversion to a record type whose members a string, an array, a
    /// number or a function has (`{ length: number }`), read off the value
    /// (`smelt_record_source`, `record_coercion::builtin_member_keys`).
    BuiltinRecord,
    /// Typed deep equality of generated records (`SmeltDeepEq`,
    /// `crate::deep_equality`).
    DeepEq,
    /// The erased `SmeltErasedFunction` adapter.
    ErasedFunction,
    /// The erased generic list aliases.
    ///
    /// A list of a type parameter is a cheap necessary condition, not an exact
    /// one: a parameter in scope everywhere it appears renders as a Rust generic
    /// and never reaches a helper.
    ErasedListAlias,
    /// `Option<SmeltUnknown>` property reads.
    OptionalUnknownRead,
    /// A `T | null` type somewhere in the program: the two-absence erasure
    /// helper (`smelt_nullish_unknown_or_undefined`).
    NullCodec,
    /// A list mutated through an assertion of an erased array, committed back
    /// in place (`smelt_erased_list_write_back`).
    ErasedListWriteBack,
    /// `flat` over erased values (`smelt_flat_erased`).
    ErasedFlat,
    /// A record field stored as an accessor.
    Accessors,
    /// An optional record field stored with its key presence
    /// (`SmeltPresence`, `crate::presence_storage`).
    Presence,
    /// A record that keeps the properties of a typed JSON decode its type
    /// does not declare (`SmeltJsonExtras`, `crate::json_extras`).
    JsonExtras,
    /// A value a view left in a property whose field cannot hold it
    /// (`crate::stray_storage`).
    Strays,
    /// The conversions of an `i32` that is a type argument
    /// ([`converts_int32_values`]).
    Int32Values,
    /// Python's number formatting.
    PythonNumberFormat,
    /// The shortest digits of a number, apart from any layout.
    ShortestDigits,
    /// `Number.prototype`'s formatting methods (`toFixed`, `toPrecision`,
    /// `toExponential`, `toString(radix)`).
    NumberMethods,
    /// The `tokio` crate.
    DepTokio,
    /// The `genawaiter` crate.
    DepGenawaiter,
    /// The `reqwest` crate.
    DepReqwest,
    /// The `serde_json` crate.
    DepSerdeJson,
    /// The Python `re` crates (`regex`, `fancy-regex`).
    DepRegex,
    /// The `regress` crate: what the JavaScript `SmeltRegExp` runtime is gated on.
    DepRegress,
    /// A value of type `RegExp`. The erased carrier brings the `SmeltRegExp`
    /// runtime along by itself, for a method called on an erased text.
    RegexpValues,
    /// Splitting a text: a TypeScript separator may be a `RegExp`, so
    /// [`RuntimeDemand::scan_body_in`] resolves this to [`Need::DepRegress`] in a
    /// TypeScript body and drops it in a Python one. It is never left set.
    TextSplit,
    /// The `rand` crate.
    DepRand,
    /// The `chrono` crate.
    DepChrono,
    /// The `jiff` crate.
    DepJiff,
    /// The `url` crate.
    DepUrl,
    /// The `unicode-normalization` crate.
    DepUnicodeNormalization,
    /// The `uuid` crate.
    DepUuid,
    /// The SHA crates.
    DepSha,
    /// The `hmac` crate.
    DepHmac,
    /// The `md-5` crate.
    DepMd5,
    /// The `indexmap` crate, which the insertion-ordered dictionary renders as.
    DepIndexMap,
}

/// [`RuntimeDemand`] holds one bit per [`Need`] in [`DEMAND_WORDS`] `u128`s: a
/// need past the last word would alias a lower bit in a release build, so the
/// bound is checked where the enum is.
const _: () = assert!(
    Need::ALL.len() <= DEMAND_WORDS * 128,
    "Need outgrew the demand bitset"
);

/// The number of `u128` words [`RuntimeDemand`]'s bitset spans.
const DEMAND_WORDS: usize = 3;

/// The declared dependency graph: a family on the left is written against every
/// family on the right, so demanding it demands them.
///
/// Two families that only ever appear *inside* another block's emission and are
/// decided per use site, `Typeof` and `ConcatSpread`, have no edge to `Unknown`
/// on purpose: a `typeof` over a concrete value or a `concat` of concrete lists
/// is rendered inline, needs no helper, and must not pull the erased carrier into
/// a wholly typed program. Their helpers exist for an erased operand, which the
/// type table already demands.
const REQUIRES: &[(Need, &[Need])] = &[
    (Need::KeptKeys, &[Need::Strays]),
    // The undeclared properties of a decoded record are erased values.
    (Need::JsonExtras, &[Need::Unknown]),
    // The length a function was created with is on its identity.
    (Need::FunctionLengths, &[Need::FunctionIdentity]),
    // The function that counts takes a list of erased values, and is found by
    // the address of its adapter.
    (
        Need::CountedCalls,
        &[Need::FunctionIdentity, Need::Unknown, Need::PanicRoute],
    ),
    // How a function value binds its arguments is on its identity.
    (
        Need::PyHeldCall,
        &[
            Need::PyCallBinding,
            Need::FunctionIdentity,
            Need::PyValue,
            Need::Record,
        ],
    ),
    // An adapter of a function takes the name with the identity.
    (Need::FunctionNames, &[Need::FunctionIdentity]),
    (Need::MethodSlots, &[Need::FunctionIdentity]),
    (Need::Strays, &[Need::Unknown, Need::JsString, Need::Record]),
    (
        Need::AccessorDicts,
        &[
            Need::Unknown,
            Need::JsString,
            Need::Record,
            Need::LiveDicts,
            Need::StoredGetters,
        ],
    ),
    // The carrier's own surface.
    (
        Need::Unknown,
        &[
            Need::SmeltList,
            Need::Record,
            Need::FunctionIdentity,
            Need::JsKeyed,
            Need::PanicRoute,
            Need::DepRegress,
            Need::DepChrono,
            Need::DepTokio,
            // The erased string payload is a `JsString`.
            Need::JsString,
            // An erased number answers its `Number.prototype` members.
            Need::NumberMethods,
            // An erased typed array stores through its element codec.
            Need::ElementStore,
        ],
    ),
    (Need::SmeltList, &[Need::ObjectIds]),
    (Need::ListOrder, &[Need::SmeltList]),
    // The key index hashes with the record store's hasher.
    (Need::JsKeyed, &[Need::ObjectIds, Need::Record]),
    // A `Counter`, a `defaultdict` and an `OrderedDict` find a key as a dict does.
    (Need::PyCollections, &[Need::JsKeyed]),
    (Need::OptionalKeys, &[Need::JsKeyed]),
    // `smelt_js_string_to_number` trims and checks a `JsStr`, then converts
    // through the `&str` rule.
    (Need::JsString, &[Need::StringToNumber]),
    (Need::PythonNumberFormat, &[Need::ShortestDigits]),
    (Need::NumberMethods, &[Need::ShortestDigits]),
    (Need::PyRepr, &[Need::PythonNumberFormat]),
    (
        Need::ErasedPatternCall,
        &[Need::Unknown, Need::DepRegress, Need::HeldRegexp],
    ),
    (Need::PyException, &[Need::PyRepr]),
    (Need::PyExceptionClass, &[Need::PyException]),
    (Need::PyExceptionContext, &[Need::PyException]),
    (Need::PyTask, &[Need::PyException, Need::Timers]),
    (Need::Record, &[Need::ObjectIds, Need::Slots]),
    (Need::PythonDivision, &[Need::PyException]),
    // An `int` raises Python's arithmetic errors and prints through `repr`.
    (Need::PyInt, &[Need::PyException, Need::PyRepr]),
    (Need::IntBools, &[Need::PyInt]),
    (
        Need::IntMembers,
        &[Need::IntBools, Need::PyIntEnum, Need::PyValue],
    ),
    (Need::PyHash, &[Need::PyInt]),
    (Need::PyIntEnum, &[Need::PyInt]),
    (
        Need::PyHashValue,
        &[Need::PyHash, Need::PyValue, Need::PyObjectHash],
    ),
    (Need::PyObjectHash, &[Need::PyInt, Need::PyUnhashable]),
    (Need::PyUnhashable, &[Need::PyException, Need::PanicRoute]),
    (Need::PyUnhashableContainers, &[Need::PyUnhashable]),
    (Need::PyListStore, &[Need::PyException]),
    (
        Need::PyStrMethods,
        &[Need::PyException, Need::PyStrPositions],
    ),
    (Need::PyStrPositions, &[Need::PyException]),
    (
        Need::PyValue,
        &[
            Need::PyException,
            Need::PyInt,
            Need::PyRepr,
            Need::PanicRoute,
        ],
    ),
    // `a - b` of two sets makes a set whatever member types the two hold.
    (
        Need::PyValueOps,
        &[Need::PyValue, Need::PrimSet, Need::PythonDivision],
    ),
    (
        Need::PyCallBinding,
        &[Need::PyException, Need::PyInt, Need::SmeltList],
    ),
    (
        Need::PyValueMethods,
        &[
            Need::PyCallBinding,
            Need::PyValueOps,
            Need::PyListSort,
            Need::PySort,
            Need::PyStrMethods,
            Need::PyStrPositions,
            Need::PythonDictRead,
            Need::PyObjectHash,
            Need::SmeltList,
        ],
    ),
    (
        Need::PyWide,
        &[
            Need::PyValueMethods,
            Need::LinkedLists,
            Need::JsKeyed,
            Need::PrimSet,
        ],
    ),
    (Need::PyTypedParams, &[Need::PyValue]),
    (Need::PyTypedDict, &[Need::PyValueMethods, Need::Record]),
    // A container raises Python's lookup errors (`smelt_py_key_error` is the
    // checked dict read's), counts in `int`s, prints through `repr`, and hands
    // out its contents as identity-bearing lists.
    (
        Need::PyCollections,
        &[
            Need::PyException,
            Need::PyInt,
            Need::PyRepr,
            Need::PythonDictRead,
            Need::SmeltList,
        ],
    ),
    (Need::PyRange, &[Need::PyException, Need::PyInt]),
    (
        Need::PyRangeObject,
        &[Need::PyRange, Need::PyRepr, Need::SmeltList],
    ),
    (Need::PyOsError, &[Need::PyException, Need::PyRepr]),
    (Need::PyText, &[Need::PyException, Need::PyRepr]),
    (Need::PyBytes, &[Need::PyText, Need::PyInt]),
    // A file or path answers lists of texts and counts in `int`s.
    (
        Need::PyPath,
        &[Need::PyText, Need::PyOsError, Need::PyInt, Need::SmeltList],
    ),
    (
        Need::PyFile,
        &[
            Need::PyHandle,
            Need::PyText,
            Need::PyOsError,
            Need::PyInt,
            Need::SmeltList,
        ],
    ),
    (
        Need::PySystem,
        &[
            Need::PyText,
            Need::PyOsError,
            Need::PyInt,
            Need::SmeltList,
            Need::Record,
        ],
    ),
    (Need::PyStandardFiles, &[Need::PyFile, Need::PyPrint]),
    (Need::PyExit, &[Need::PyException, Need::PyInt]),
    (
        Need::PyProcess,
        &[Need::PySystem, Need::PyBytes, Need::PyValue, Need::PyRepr],
    ),
    (
        Need::PyShutil,
        &[
            Need::PySystem,
            Need::PyPath,
            Need::PyOsError,
            Need::PyValue,
            Need::PyRepr,
            Need::PrimSet,
        ],
    ),
    (Need::PyTemporary, &[Need::PyShutil, Need::PyHandle]),
    (
        Need::PyArgparse,
        &[
            Need::PySystem,
            Need::PyExit,
            Need::PyPrint,
            Need::PyRepr,
            Need::DepRegex,
        ],
    ),
    (
        Need::PyRe,
        &[
            Need::PyText,
            Need::PyInt,
            Need::SmeltList,
            Need::PyTuple,
            Need::Record,
            Need::DepRegex,
        ],
    ),
    (
        Need::PyTuple,
        &[
            Need::PyException,
            Need::PyInt,
            Need::PyRepr,
            Need::SmeltList,
        ],
    ),
    (
        Need::PyFrozenSet,
        &[Need::PyException, Need::PyInt, Need::PyRepr, Need::PrimSet],
    ),
    (
        Need::PyDictView,
        &[Need::PyRepr, Need::SmeltList, Need::PyWalk],
    ),
    (Need::PyJsonLoads, &[Need::PyException, Need::PyInt]),
    // `format` of an `int` reads a `SmeltPyInt`, of a `float` its `repr`.
    (
        Need::PyFormat,
        &[Need::PyException, Need::PyInt, Need::PythonNumberFormat],
    ),
    (
        Need::PyPercent,
        &[Need::PyFormat, Need::PyValueOps, Need::PyStrMethods],
    ),
    (Need::PythonDictRead, &[Need::PyException]),
    (Need::PyWalk, &[Need::PyException]),
    (Need::PyNumberKey, &[Need::PyInt]),
    // A checked binding read raises through the error its language throws.
    (Need::BindingTdz, &[Need::Binding, Need::Unknown]),
    (Need::BindingPy, &[Need::Binding, Need::PyException]),
    // The checked read indexes the identity-bearing list it is handed.
    (Need::PythonListRead, &[Need::PyException, Need::SmeltList]),
    (Need::PythonUnpack, &[Need::PyException, Need::SmeltList]),
    (Need::PrimSet, &[Need::ObjectIds, Need::Slots]),
    (
        Need::ContainerClasses,
        &[Need::ClassTags, Need::Unknown, Need::JsString],
    ),
    (Need::ClassTags, &[Need::JsString]),
    (Need::GlobalRegexp, &[Need::Unknown]),
    (
        Need::DepRegress,
        &[Need::ObjectIds, Need::JsString, Need::JsSubstitution],
    ),
    (Need::Date, &[Need::ObjectIds, Need::HostOrigins]),
    (Need::ObjectIntegrity, &[Need::Unknown, Need::ObjectIds]),
    (Need::LocaleCompare, &[Need::JsString]),
    (Need::DateLocalTime, &[Need::DepChrono]),
    (Need::DateLocalString, &[Need::DateLocalTime]),
    (Need::DateUtcString, &[Need::DepChrono]),
    (Need::DateLocalString, &[Need::DateZoneId]),
    (
        Need::DateFormat,
        &[
            Need::DateLocalTime,
            Need::ObjectIds,
            Need::HostOrigins,
            Need::ListedHost,
            Need::PanicRaise,
        ],
    ),
    (Need::DateFormatListed, &[Need::DateFormat]),
    (Need::DateFormatChoice, &[Need::DateFormat]),
    (Need::DateFormatRange, &[Need::DateFormat]),
    (Need::DateFormatParts, &[Need::DateFormat]),
    (
        Need::DateFormatResolved,
        &[Need::DateFormat, Need::ZoneShown, Need::DateZoneId],
    ),
    (Need::DateFormatKept, &[Need::DateFormat]),
    (Need::LocaleCalendars, &[Need::DateFormat]),
    (Need::LocaleTag, &[Need::DateFormat]),
    (
        Need::LocaleZone,
        &[Need::DateFormat, Need::Zones, Need::DateZoneId],
    ),
    (Need::ZoneRules, &[Need::Zones, Need::DepJiff]),
    (Need::WrittenZones, &[Need::DateFormat, Need::Zones]),
    (Need::ZoneShown, &[Need::DateFormat]),
    (Need::ZoneAsked, &[Need::ZoneShown, Need::ZoneRules]),
    (
        Need::DateTimezoneContext,
        &[
            Need::Date,
            Need::DateLocalString,
            Need::ZoneRules,
            Need::Unknown,
        ],
    ),
    // A step nobody can catch a throw of unwinds. The state machine itself is
    // typed: only its erased views, compiled in with the carrier, name it.
    (Need::IteratorResult, &[Need::PanicRoute]),
    // What a body throws is the language's (`RuntimeDemand::of_with`).
    (
        Need::Generator,
        &[Need::IteratorResult, Need::DepGenawaiter],
    ),
    // These are emitted inside the carrier's block, or carry its values.
    (Need::Timers, &[Need::Unknown]),
    (Need::AllSettled, &[Need::Unknown]),
    (Need::PromiseAny, &[Need::Unknown]),
    (Need::PanicRaise, &[Need::PanicRoute]),
    (Need::AbsentRead, &[Need::PanicRaise]),
    (Need::Unknown, &[Need::ErrorStack]),
    (Need::ErrorStack, &[Need::JsString]),
    (Need::Accessors, &[Need::PanicRaise]),
    (Need::MethodCheck, &[Need::Unknown]),
    (Need::ClaimedRead, &[Need::Unknown]),
    // The error of a module is a thrown value, caught across an unwind too.
    (Need::ModuleState, &[Need::Timers, Need::PanicRaise]),
    (Need::UnionArmExcluded, &[Need::PanicRaise]),
    (Need::UntypedItems, &[Need::UntypedList]),
    (Need::RecordViews, &[Need::UnionArmExcluded]),
    (Need::ListLength, &[Need::PanicRaise]),
    (Need::PyListSort, &[Need::PyException, Need::PanicRoute]),
    // A typed list linked to an erased view throws a `TypeError` when it
    // would have to hold a value of another kind (`smelt_list_throw`).
    (
        Need::ListLinks,
        &[Need::LiveArrays, Need::Unknown, Need::LinkedLists],
    ),
    // Its lists, `Map`s and `Set`s are shared with it.
    (Need::SharedDictionaries, &[Need::MixedEntries]),
    // A container among its entries is one object at both types.
    (Need::MixedEntries, &[Need::ArgumentAliases]),
    // An untyped container becomes a live view of the typed one.
    (
        Need::ArgumentAliases,
        &[Need::Unknown, Need::LiveArrays, Need::LiveDicts],
    ),
    // The two element types are a live record and its dictionary view.
    (Need::RecordListLinks, &[Need::Unknown, Need::LinkedLists]),
    (
        Need::FunctionListLinks,
        &[Need::FunctionIdentity, Need::LinkedLists],
    ),
    (
        Need::ViewedLists,
        &[Need::Unknown, Need::LiveArrays, Need::LinkedLists],
    ),
    (Need::LinkedLists, &[Need::SmeltList, Need::PanicRaise]),
    (
        Need::StructuredClone,
        &[Need::StructuredCloneThrows, Need::PanicRaise],
    ),
    (Need::StructuredCloneTyped, &[Need::CloneMemo]),
    (
        Need::StructuredCloneThrows,
        &[Need::CloneMemo, Need::Unknown],
    ),
    (Need::DefineProperties, &[Need::Unknown]),
    (Need::PropertyDescriptor, &[Need::Unknown]),
    (Need::ReflectGet, &[Need::Unknown]),
    (Need::ReflectSet, &[Need::Unknown]),
    (Need::SetPrototypeOf, &[Need::Unknown]),
    // It erases to the interned constructor object.
    (Need::HostConstructor, &[Need::Unknown]),
    // The prototype methods read their receiver from the `this` channel.
    (
        Need::ClassPrototypeMethods,
        &[Need::Unknown, Need::ThisChannel],
    ),
    (Need::ThisChannel, &[Need::Unknown]),
    (Need::ThisRead, &[Need::ThisChannel]),
    // A receiver that is no such instance fails to convert, which is caught.
    (Need::MethodReceivers, &[Need::ThisRead, Need::PanicRoute]),
    (Need::PromiseReceiver, &[Need::Construct]),
    (Need::Construct, &[Need::Unknown, Need::ThisChannel]),
    (Need::InstanceOfValue, &[Need::Unknown]),
    (Need::ClassValue, &[Need::Unknown]),
    (
        Need::EvaluationClasses,
        &[Need::ClassValue, Need::InstanceOfValue],
    ),
    (Need::ClassSides, &[Need::ClassValue]),
    (Need::SideProperties, &[Need::ClassValue]),
    (Need::VitestMock, &[Need::Unknown]),
    (Need::FastCheck, &[Need::Unknown, Need::VitestMock]),
    (Need::HostOverride, &[Need::Unknown]),
    (Need::ErasedFunction, &[Need::Unknown]),
    // A throw of a branded error record crosses the erased channel even where
    // the value the operation answers is concrete.
    (Need::UriDecode, &[Need::Unknown, Need::UriEncode]),
    (Need::Base64, &[Need::Unknown]),
    (Need::RegExpCompile, &[Need::Unknown]),
    (Need::RegexpLiterals, &[Need::DepRegress]),
    (Need::UrlThrowing, &[Need::Unknown, Need::Url]),
    (
        Need::TypedArrayViewChecked,
        &[Need::Unknown, Need::ByteArray],
    ),
    (
        Need::StringRepeatChecked,
        &[Need::PanicRaise, Need::JsString],
    ),
    (
        Need::NumberFormatChecked,
        &[Need::PanicRaise, Need::NumberMethods],
    ),
    (
        Need::StringNormalizeTo,
        &[Need::PanicRaise, Need::DepUnicodeNormalization],
    ),
    (
        Need::DataViewAccess,
        &[Need::Unknown, Need::ByteArray, Need::DataView],
    ),
    (Need::BigInt, &[Need::Unknown]),
    (Need::BoxedPrimitives, &[Need::Unknown]),
    (Need::PrototypeMembers, &[Need::Unknown, Need::ThisChannel]),
    (Need::PrototypeToJson, &[Need::PrototypeMembers]),
    // A symbol erases to the carrier's `Symbol` tag and its key form is the
    // reserved spelling the carrier's objects store it under.
    (Need::Symbol, &[Need::Unknown]),
    // The host families.
    (
        Need::Response,
        &[Need::Headers, Need::Body, Need::ObjectIds],
    ),
    (
        Need::Request,
        &[Need::Headers, Need::Body, Need::ObjectIds, Need::DepUrl],
    ),
    (
        Need::Headers,
        &[Need::ObjectIds, Need::HostOrigins, Need::ListedHost],
    ),
    (Need::Body, &[Need::ObjectIds, Need::ListedHost]),
    (Need::BodyHostMethod, &[Need::JsonParse]),
    (Need::JsonParse, &[Need::DepSerdeJson]),
    (Need::ErasedAnswer, &[Need::Unknown]),
    (
        Need::HttpServer,
        &[
            Need::Headers,
            Need::EventEmitter,
            Need::Timers,
            Need::ObjectIds,
            Need::HostOrigins,
        ],
    ),
    (
        Need::FetchServer,
        &[Need::HttpServer, Need::Response, Need::Request],
    ),
    // A listener is stored and compared as an erased callable, and the emitter
    // record converts through the carrier's `SmeltFromUnknown`.
    (
        Need::EventEmitter,
        &[Need::Unknown, Need::ObjectIds, Need::HostOrigins],
    ),
    (Need::Url, &[Need::UrlSearchParams, Need::HostOrigins]),
    (Need::Abort, &[Need::Unknown, Need::ObjectIds]),
    (Need::Error, &[Need::Unknown, Need::ObjectIds, Need::Typeof]),
    (
        Need::UrlSearchParams,
        &[Need::ObjectIds, Need::HostOrigins, Need::DepUrl],
    ),
    (
        Need::FormData,
        &[Need::Blob, Need::ObjectIds, Need::HostOrigins, Need::DepUrl],
    ),
    (
        Need::Blob,
        &[Need::ByteArray, Need::ObjectIds, Need::ListedHost],
    ),
    (
        Need::TextEncoder,
        &[Need::ByteArray, Need::ObjectIds, Need::HostOrigins],
    ),
    (
        Need::TextDecoder,
        &[Need::ByteArray, Need::ObjectIds, Need::HostOrigins],
    ),
    (
        Need::ByteArray,
        &[Need::ObjectIds, Need::HostOrigins, Need::ElementStore],
    ),
    (Need::CryptoRandomValues, &[Need::ByteArray]),
    (Need::CryptoDigest, &[Need::ByteArray, Need::DepSha]),
    (
        Need::CryptoKey,
        &[Need::Unknown, Need::ByteArray, Need::DepSha, Need::DepHmac],
    ),
    (
        Need::NodeHash,
        &[
            Need::Unknown,
            Need::ByteArray,
            Need::ObjectIds,
            Need::HostOrigins,
            Need::DepSha,
            Need::DepMd5,
            Need::TextEncoding,
        ],
    ),
    (Need::TextEncoding, &[Need::Unknown, Need::ByteArray]),
    (
        Need::ProcessStream,
        &[Need::Unknown, Need::StreamWrite, Need::TextEncoding],
    ),
    (Need::ProcessEnv, &[Need::JsString, Need::Record]),
    (
        Need::ConsoleObject,
        &[Need::Unknown, Need::ConsoleLine, Need::ConsoleFormatObject],
    ),
    (
        Need::ConsoleFormat,
        &[
            Need::ConsoleLine,
            Need::JsString,
            Need::ParseNumber,
            Need::StringToNumber,
        ],
    ),
    (Need::InspectStyles, &[Need::JsString]),
    (
        Need::ConsoleFormatObject,
        &[
            Need::ConsoleFormat,
            Need::InspectStyles,
            Need::Unknown,
            Need::DepSerdeJson,
            Need::PanicRaise,
        ],
    ),
    (Need::StreamWrite, &[Need::ConsoleLine, Need::OutputErrors]),
    (
        Need::Sqlite,
        &[Need::Unknown, Need::ByteArray, Need::HostOrigins],
    ),
];

/// Whether what `mir` needs of the erased runtime depends on what it does to its
/// values and not on their types alone: it has type parameters, or is a program of
/// Python, whose own types all have a Rust type.
pub(crate) fn asks_each_operation(mir: &Mir) -> bool {
    has_type_parameters(mir) || crate::stdlib::is_python(mir)
}

/// Whether the program declares a generic class, interface or function, or
/// names a type parameter, which a generic closure alone may declare.
pub(crate) fn has_type_parameters(mir: &Mir) -> bool {
    mir.types
        .all()
        .iter()
        .any(|ty| matches!(ty, Type::TypeParam { .. }))
        || mir
            .classes
            .iter()
            .any(|class| !class.type_params.is_empty())
        || mir
            .interfaces
            .iter()
            .any(|interface| !interface.type_params.is_empty())
        || mir
            .functions
            .iter()
            .any(|function| !function.type_params.is_empty())
}

/// Whether a body asks something only the type argument of a type parameter
/// knows (`SmeltPyTyped`): which class a value is of, what its Python text is,
/// or how it is stored as a value of no static type, which it may be where the
/// body holds both.
fn asks_type_argument(
    mir: &Mir,
    locals: &[LocalDecl],
    blocks: &[BasicBlock],
    return_ty: smelt_hir::TypeId,
) -> bool {
    let holds = |wanted: fn(&Type) -> bool| {
        locals
            .iter()
            .map(|local| local.ty)
            .chain([return_ty])
            .any(|ty| {
                mir.types
                    .get(ty)
                    .is_some_and(|found| type_holds(mir, found, wanted))
            })
    };
    holds(|ty| matches!(ty, Type::TypeParam { .. }))
        && (holds(|ty| matches!(ty, Type::PyValue))
            || asks_python_class(blocks)
            || writes_type_param_text(mir, locals, blocks)
            || raises_type_param_key(mir, locals, blocks))
}

/// Whether a missing dict key a body looks up is, or holds, one of a type
/// parameter: the `KeyError` it raises carries the key's text.
fn raises_type_param_key(mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) -> bool {
    assigned_values(blocks).any(|value| {
        matches!(
            value,
            Rvalue::PythonDictRead { key, .. } | Rvalue::DictPop { key, default: None, .. }
                if reads_type_param(mir, locals, key)
        ) || matches!(
            value,
            Rvalue::PyCollectionOp { method, args, .. }
                if method.names_missing_key()
                    && args.first().is_some_and(|key| reads_type_param(mir, locals, key))
        )
    })
}

/// The two types of every `==` of a Python body whose sides differ, neither of
/// them without a static type.
fn types_compared(mir: &Mir) -> impl Iterator<Item = Vec<smelt_hir::TypeId>> {
    let says_nothing = |ty| {
        mir.types.get(ty).is_none_or(|kind| {
            type_holds(mir, kind, |part| {
                matches!(part, Type::Unknown | Type::PyValue | Type::TypeParam { .. })
            })
        })
    };
    crate::record_identity::bodies(mir)
        .filter(|(_, _, language)| *language == smelt_hir::Language::Python)
        .flat_map(move |(locals, blocks, _)| {
            assigned_values(blocks).filter_map(move |value| {
                let Rvalue::Binary {
                    op: smelt_hir::BinOp::Eq | smelt_hir::BinOp::NotEq,
                    lhs,
                    rhs,
                } = value
                else {
                    return None;
                };
                let read =
                    |operand| crate::generic_inspection::inspected_type(mir, locals, operand);
                Some((read(lhs)?, read(rhs)?))
            })
        })
        .filter(move |(left, right)| left != right && !says_nothing(*left) && !says_nothing(*right))
        .map(|(left, right)| vec![left, right])
}

/// Whether a Python body compares values that are, or hold, one of a type
/// parameter: `==`, `is`, or the search `in` and `list.index` make.
fn compares_type_param(mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) -> bool {
    let holds_param = |operand: &Operand| reads_type_param(mir, locals, operand);
    assigned_values(blocks).any(|value| {
        if let Rvalue::Binary { op, lhs, rhs } = value {
            let read = |operand| crate::generic_inspection::inspected_type(mir, locals, operand);
            let two_instantiations = read(lhs).zip(read(rhs)).is_some_and(|(left, right)| {
                crate::emitter::python_value::instantiates_one_class_twice(mir, left, right)
            });
            return crate::generic_inspection::is_equality(*op)
                && (holds_param(lhs) || holds_param(rhs) || two_instantiations);
        }
        if let Rvalue::ListContains { item, .. }
        | Rvalue::ListCount { item, .. }
        | Rvalue::ListIndex { item, .. }
        | Rvalue::ListRemove { item, .. }
        | Rvalue::ListSearch { item, .. }
        | Rvalue::TupleContains { item, .. } = value
        {
            return holds_param(item);
        }
        matches!(value, Rvalue::PyCollectionOp { method, receiver, .. }
                if method.compares_values() && holds_param(receiver))
    })
}

/// Whether a body changes or copies a container of a type parameter's values. In a
/// program whose containers may hold a value of another type (`Need::PyWide`), it
/// does so by those values as Python has them.
fn copies_type_param(mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) -> bool {
    assigned_values(blocks)
        .filter(|value| crate::emitter::wide_operation::copies_items(value))
        .any(|value| {
            let mut holds_param = false;
            value.reads(|operand| holds_param |= reads_type_param(mir, locals, operand));
            holds_param
        })
}

/// Whether `operand` reads a value that is or holds one of a type parameter,
/// or a part of such a value.
fn reads_type_param(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> bool {
    let local = match operand.place() {
        Some(
            Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. },
        ) => local,
        Some(Place::Global { .. }) | None => return false,
    };
    local_type(locals, *local)
        .and_then(|ty| mir.types.get(ty))
        .is_some_and(|ty| type_holds(mir, ty, |found| matches!(found, Type::TypeParam { .. })))
}

/// Whether a body asks which class a value is of when it runs.
fn asks_python_class(blocks: &[BasicBlock]) -> bool {
    assigned_values(blocks).any(|value| {
        matches!(
            value,
            Rvalue::PyValueInstance { .. }
                | Rvalue::PyValueTypeName { .. }
                | Rvalue::PyValueCall { .. }
                | Rvalue::PyValueMeasured { .. }
                | Rvalue::PyValueMethod { .. }
                | Rvalue::PyValueContains { .. }
                | Rvalue::PyValueIterate { .. }
                | Rvalue::PyValueUnpack { .. }
                | Rvalue::PyValueRead { .. }
                | Rvalue::PySorted { .. }
                | Rvalue::PyListSort { .. }
                | Rvalue::PyExtremum { .. }
        )
    })
}

/// Whether a body asks the Python text of a value that is, or holds, one of a
/// type parameter.
fn writes_type_param_text(mir: &Mir, locals: &[LocalDecl], blocks: &[BasicBlock]) -> bool {
    let holds_param = |operand: &Operand| reads_type_param(mir, locals, operand);
    assigned_values(blocks).any(|value| {
        if let Rvalue::PyStr { value: text_of } | Rvalue::PyRepr { value: text_of } = value {
            return holds_param(text_of);
        }
        if let Rvalue::PyExceptionNew { args, .. } | Rvalue::PyExceptionArgsNew { args, .. } = value
        {
            return args.iter().any(holds_param);
        }
        false
    })
}

/// Whether a body makes an `OSError` of the number and the text of a failed
/// system call: of two arguments at least, where one is a message.
fn tells_of_a_system_call(mir: &Mir, blocks: &[BasicBlock]) -> bool {
    assigned_values(blocks).any(|value| {
        if let Rvalue::PyExceptionNew { classes, args } = value {
            let is_os_error =
                |class: &smelt_hir::Symbol| mir.symbols.get(*class) == Some("OSError");
            return args.len() > 1 && classes.iter().any(is_os_error);
        }
        matches!(value, Rvalue::PyExceptionArgsNew { args, of_os_error: true } if args.len() > 1)
    })
}

/// Every value a statement of a body assigns.
fn assigned_values(blocks: &[BasicBlock]) -> impl Iterator<Item = &Rvalue> {
    blocks.iter().flat_map(|block| {
        let checked = match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) => Some(&**value),
            _ => None,
        };
        block
            .statements
            .iter()
            .filter_map(Statement::value)
            .chain(checked)
    })
}

/// Whether `ty` is, or holds, a type `wanted` accepts.
pub(crate) fn type_holds(mir: &Mir, ty: &Type, wanted: impl Fn(&Type) -> bool + Copy) -> bool {
    wanted(ty) || ty.children().any(|child| mir.types.holds(child, wanted))
}

/// Proof that the closed demand holds a need: only [`RuntimeDemand::require`]
/// constructs one, so a runtime use that takes it cannot be written for a
/// family the program does not carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Demanded {
    /// The need demanded; private, so only [`RuntimeDemand::require`] can
    /// construct the proof.
    _need: Need,
}

/// Proof that the program carries the erased runtime carrier: the token every
/// carrier template takes (see `FunctionEmitter::carrier_format`), obtained
/// from [`RuntimeDemand::carrier`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct CarrierUse {
    /// Private, so only [`RuntimeDemand::carrier`] can construct one.
    _proof: (),
}

/// The needs the emitter records while it writes the program
/// (`EmitContext::note_emitted_need`) instead of the scan predicting them:
/// only the emitter knows whether a union projection excludes an arm, since
/// whether a union renders as an enum is its decision. The crate builder
/// settles the prelude once the program is written, so a need here may gate
/// runtime items only: no rendering choice reads it, and its `requires`
/// closure stays in this list (`emitted_needs_close_over_themselves`).
pub(crate) const EMITTED_NEEDS: &[Need] = &[
    Need::UnionArmExcluded,
    Need::RecordViews,
    Need::AbsentRead,
    Need::BuiltinRecord,
    Need::PanicRaise,
    Need::PanicRoute,
    Need::ListWalks,
    Need::Columns,
    Need::MapViews,
    Need::NumberRemainder,
    Need::SharedContainers,
    Need::PyListSort,
    Need::PyException,
    Need::PyExceptionClass,
    Need::PyExceptionContext,
    Need::PyRepr,
    Need::PythonNumberFormat,
    Need::ShortestDigits,
    Need::UntypedNumber,
    Need::UntypedText,
    Need::UntypedList,
    Need::UntypedItems,
    Need::CallbackListViews,
    Need::UntypedDictionary,
    Need::UntypedEntries,
    Need::TypedCallable,
    Need::ErasedCallable,
    Need::CallableHandleRead,
    Need::CallableHandleOf,
    Need::DateFromParts,
    Need::DateText,
    Need::TimeValue,
    Need::Typeof,
];

/// The closed set of everything one program demands of the runtime.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RuntimeDemand {
    /// One bit per [`Need`] (see [`word`] and [`bit`]), closed over
    /// [`REQUIRES`].
    needs: [u128; DEMAND_WORDS],
}

/// Whether the program converts an `int32` where only a trait can say how: as
/// the type argument of a record (`Cell<int32>`), written or because a generic
/// record sees an `int32` property, as a value kept beside such a property, or
/// because a view declares the property as another type and may write it.
fn converts_int32_values(
    mir: &Mir,
    views: &crate::structural_views::StructuralViews,
    demand: &RuntimeDemand,
) -> bool {
    let Some(int32) = mir.types.lookup(&Type::FixedInt(smelt_hir::IntWidth::I32)) else {
        return false;
    };
    demand.has(Need::Strays)
        || mir
            .types
            .all()
            .iter()
            .any(|ty| matches!(ty, Type::Class { args, .. } if args.contains(&int32)))
        || views.participants().any(|source| {
            views.targets(source).iter().any(|target| {
                crate::structural_views::instance_args(mir, source, *target)
                    .is_some_and(|args| args.contains(&int32))
                    || views_at_another_type(mir, source, *target, int32)
            })
        })
}

/// Whether the record `target` declares a property that `source` stores as
/// `held`, optional or not, at another type.
fn views_at_another_type(
    mir: &Mir,
    source: smelt_hir::Symbol,
    target: smelt_hir::Symbol,
    held: smelt_hir::TypeId,
) -> bool {
    let properties =
        |record| crate::structural_views::view_source_fields(mir, record).unwrap_or_default();
    let wanted = properties(target);
    properties(source).iter().any(|field| {
        smelt_hir::type_normalize::peel_optional(&mir.types, field.ty).0 == held
            && wanted
                .iter()
                .any(|seen| seen.name == field.name && seen.ty != field.ty)
    })
}

impl RuntimeDemand {
    /// Scans `mir` once and closes what it found over the `requires` graph.
    #[must_use]
    #[cfg(test)]
    pub(crate) fn of(
        mir: &Mir,
        reference_classes: &std::collections::HashSet<smelt_hir::Symbol>,
    ) -> Self {
        let planned = crate::stray_storage::PlannedViews::of(mir);
        Self::of_with(mir, reference_classes, &planned, Self::default())
    }

    /// [`Self::of`], with what is `known` to be needed beside what the scan
    /// finds: what a body does to a value of a type parameter is no fact of the
    /// scan (`crate::emitter`'s `carrier_use`).
    pub(crate) fn of_with(
        mir: &Mir,
        reference_classes: &std::collections::HashSet<smelt_hir::Symbol>,
        crate::stray_storage::PlannedViews { views, strays }: &crate::stray_storage::PlannedViews,
        known: Self,
    ) -> Self {
        let mut demand = known;
        if mir.objects_convert_themselves {
            demand.add(Need::ObjectToPrimitive);
        }
        // A structural view that converts a property may store a value the
        // object's field cannot hold, which goes through the erased carrier's
        // checked extraction (`smelt_view_store`). One that asks a getter, a method
        // or a nested record does not.
        let unnamed = views
            .participants()
            .any(|name| views.holds_unnamed_cells(mir, name));
        if unnamed || views.stores_through_the_erased(mir) {
            demand.add(Need::Unknown);
        }
        if !views.untyped_sides().is_empty() {
            demand.add(Need::ClassSides);
        }
        if !strays.is_empty() {
            demand.add(Need::Strays);
            if strays.replaces_methods() {
                demand.add(Need::MethodSlots);
            }
            if strays.sides_keep() {
                demand.add(Need::SideProperties);
            }
        }
        // A dictionary kept beside an object is kept as the object it is.
        if strays.kept_types(mir).into_iter().any(|kept| {
            mir.types
                .get(kept)
                .is_some_and(|ty| type_holds(mir, ty, |part| matches!(part, Type::Dict(..))))
        }) {
            demand.add(Need::LiveDicts);
        }
        if converts_int32_values(mir, views, &demand) {
            demand.add(Need::Int32Values);
        }
        // A typed list handed to an `unknown[]` slot shares its elements
        // through a link (`crate::list_links`), which reads and writes them
        // through the erased carrier and the live view's element rules.
        if crate::list_links::program_links_lists(mir) {
            demand.add(Need::ListLinks);
        }
        // The state of a module holds what its evaluation threw.
        if mir.has_module_states {
            demand.add(Need::ModuleState);
        }
        if views.has_wider_names() {
            demand.add(Need::PyWide);
        }
        if views.other_names().sees_containers_wider {
            demand.add(Need::LiveContainers);
        }
        // A list read through a wrapped view of its object.
        if views.wraps_a_list(mir) {
            demand.add(Need::ViewedLists);
            demand.add(Need::ListLinks);
        }
        // A record built from a function known only at run time takes its name
        // from the registry of names (`emitter::function_name`).
        if crate::function_identity::records_take_registered_names(mir) {
            demand.add(Need::FunctionNames);
        }
        // A typed JavaScript dictionary handed to an erased slot is a live
        // view of itself (`emitter::live_view::program_erases_dicts`).
        if crate::emitter::live_view::program_erases_dicts(mir) {
            demand.add(Need::LiveDicts);
        }
        if smelt_mir::getters::stores_getters(mir) {
            demand.add(Need::StoredGetters);
        }
        // A proxy answers a read by its trap, as a getter does.
        if (demand.has(Need::StoredGetters) || smelt_mir::getters::makes_proxies(mir))
            && crate::emitter::live_view::program_reads_stored_getters_typed(mir)
        {
            demand.add(Need::AccessorDicts);
        }
        if crate::emitter::live_view::program_shares_dictionaries(mir) {
            demand.add(Need::SharedDictionaries);
        }
        if crate::emitter::live_view::program_mixes_entries(mir) {
            demand.add(Need::MixedEntries);
        }
        if crate::emitter::live_view::program_lends_sets(mir) {
            demand.add(Need::NestedContainers);
        }
        let counted = crate::emitter::counted_calls::CountedCalls::of(mir, views);
        if counted.omits_some() {
            demand.add(Need::CountedCalls);
            // A method in a slot is kept whole as an erased function.
            if counted.counts_in_a_method() {
                demand.add(Need::ErasedFunction);
            }
        }
        if smelt_mir::int_bools::int_holds_bool(mir) {
            demand.add(Need::IntBools);
        }
        if smelt_mir::int_bools::int_holds_member(mir) {
            demand.add(Need::IntMembers);
        }
        for need in crate::date_formats::DateFormats::of(mir).needs() {
            demand.add(*need);
        }
        let reachable = ReachableTypes::of(mir);
        demand.scan_declarations(mir);
        demand.scan_types(mir, &reachable);
        // The enum of a Python union is made of its arms and compared by their
        // rules, and so are two values of different types.
        if crate::stdlib::is_python(mir) {
            let arms = reachable.ids().filter_map(|id| match mir.types.get(id) {
                Some(Type::Union(arms)) => Some(arms.clone()),
                _ => None,
            });
            for compared in arms.chain(types_compared(mir)) {
                match members_equality(mir, reference_classes, &compared) {
                    MembersEquality::Typed => {}
                    MembersEquality::Objects => demand.add(Need::PyValue),
                    // Its other pairs may be compared as objects.
                    MembersEquality::Erased => {
                        demand.add(Need::Unknown);
                        demand.add(Need::PyValue);
                    }
                }
            }
        }
        // A function re-wrapped at another callable type is still that
        // function, which the identity links say.
        if crate::function_identity::compares_adapted_functions(mir, &reachable) {
            demand.add(Need::FunctionIdentity);
        }
        for function in &mir.functions {
            demand.scan_body_in(
                function.language,
                mir,
                &function.locals,
                &function.blocks,
                function.return_ty,
            );
            // An async body returns its awaited type in MIR and is emitted as
            // a `SmeltFuture` of it, which lives in the carrier's block.
            if function.is_async {
                demand.add(Need::Unknown);
            }
            if function.language == smelt_hir::Language::Python {
                if function.is_async {
                    demand.add(Need::PyTask);
                }
                demand.add(Need::PyDictOrder);
                // A Python string is a Rust `String`, numeric text converts
                // through the `&str` rule directly.
                demand.add(Need::StringToNumber);
            }
        }
        if crate::int_enums::has_data_enum(mir) {
            demand.add(Need::PyIntEnum);
        }
        if crate::dataclass_equality::has_named_tuple(mir) {
            demand.add(Need::PyNamedTuple);
        }
        if crate::dataclass_equality::writes_a_builtin_equality(mir) {
            demand.add(Need::PyBuiltinUnequal);
        }
        // A union writes the text of the member it holds.
        let has_python_union = crate::stdlib::is_python(mir)
            && mir
                .types
                .all()
                .iter()
                .any(|ty| matches!(ty, Type::Union(_)));
        if has_python_union || !crate::object_text::object_text_classes(mir).is_empty() {
            demand.add(Need::PyRepr);
        }
        // A class's `__str__`/`__repr__` is called through its `SmeltPyRepr`
        // impl, which cannot answer an error; a raising one re-raises through
        // the panic route.
        for class in &mir.classes {
            for protocol in &class.protocols {
                if matches!(protocol, smelt_mir::MirClassProtocol::PyException { .. }) {
                    demand.add(Need::PyException);
                    demand.add(Need::PyRepr);
                }
                if matches!(protocol, smelt_mir::MirClassProtocol::Eq { .. }) {
                    demand.add(Need::PyObjectEq);
                }
                if let smelt_mir::MirClassProtocol::Eq { method, .. } = protocol
                    && mir
                        .function(*method)
                        .is_some_and(|function| function.can_throw)
                {
                    demand.add(Need::PanicRoute);
                }
                if let smelt_mir::MirClassProtocol::Str { method }
                | smelt_mir::MirClassProtocol::Repr { method } = protocol
                {
                    demand.add(Need::PyRepr);
                    if usize::try_from(method.0)
                        .ok()
                        .and_then(|index| mir.functions.get(index))
                        .is_some_and(|function| function.can_throw)
                    {
                        demand.add(Need::PanicRoute);
                    }
                }
            }
        }
        // `json.loads` at `Any` makes the lists and dictionaries of any value
        // that the document asks for, which no type of the program says.
        if mir.types.all().contains(&Type::PyValue)
            && mir.bodies().flat_map(|body| body.blocks).any(|block| {
                matches!(
                    &block.terminator,
                    Some(Terminator::Call { callee: Callee::Op(value, _), .. })
                        if matches!(**value, Rvalue::PyJsonLoads { .. })
                )
            })
        {
            demand.add(Need::JsKeyed);
            demand.add(Need::SmeltList);
        }
        for ty in crate::class_keys::keyed(mir).types {
            demand.function_keys(mir, ty);
        }
        if crate::class_keys::hashes_dynamic_values(mir) {
            demand.add(Need::PyObjectHash);
        }
        if crate::class_keys::hashing_can_raise(mir) {
            demand.add(Need::PyUnhashable);
        }
        if crate::class_keys::refuses_container_keys(mir) {
            demand.add(Need::PyUnhashableContainers);
        }
        if crate::class_identity::nests_an_exception(mir) {
            demand.add(Need::PyNestedException);
        }
        for closure in &mir.closures {
            demand.scan_body_in(
                closure.language,
                mir,
                &closure.locals,
                &closure.blocks,
                closure.return_ty,
            );
        }
        // `x.constructor` is the class value of the instance's class, which the
        // runtime builds when the program does not name the class.
        if !crate::class_observation::ObservedClasses::constructed_with_statics(mir).is_empty() {
            demand.add(Need::ClassValue);
        }
        // A class value converted to a typed dictionary is a live view of the
        // class (`SmeltClassStatics`), which the live-view runtime runs.
        if demand.has(Need::ClassValue)
            && crate::emitter::live_view::program_reads_erased_as_dicts(mir)
        {
            demand.add(Need::LiveDicts);
        }
        // `expect.any(C)` accepts what `instanceof C` does.
        if demand.has(Need::ClassValue) && demand.has(Need::VitestMock) {
            demand.add(Need::InstanceOfValue);
        }
        // A record value at a `Record<K, V>` slot crosses through its erasure
        // (`FunctionEmitter::rendered_at_type`: the dictionary is read off
        // the record's erased object, or is a view of it), so the conversion
        // needs the erased runtime even in a program with no erased type.
        crate::classify::for_each_record_flow(mir, |_, slot| {
            if matches!(mir.types.get(slot), Some(Type::Dict(_, _))) {
                demand.add(Need::Unknown);
            }
        });
        // A record built from a typed dictionary adopts it as a live view
        // (`crate::dict_adoption::RecordFlows::adopters`), which the live-view
        // runtime does, over the erased carrier and JavaScript strings.
        // A record a list or tuple hands to a dictionary slot crosses through
        // its erasure as one handed on its own does.
        let flows = crate::dict_adoption::record_flows(mir);
        if demand.has(Need::JsString)
            && !(flows.adopters.is_empty() && flows.read_as_dictionaries.is_empty())
        {
            demand.add(Need::Unknown);
        }
        // So is a list read through a view of a generic class's instance.
        if crate::class_widening::program_views_lists(mir, reference_classes, strays) {
            demand.add(Need::ViewedLists);
        }
        // A list of one at a slot of the other is the same array there.
        if flows.links_lists {
            demand.add(Need::RecordListLinks);
        }
        // A deep `==` over reference records reads them through their views
        // (`classify::deep_compares_a_reference_shape`), which only a program
        // with the erased runtime has.
        if crate::classify::deep_compares_a_reference_shape(mir, reference_classes) {
            demand.add(Need::Unknown);
        }
        // Likewise for one reached through a record's field or a type
        // argument, and the records compared field with field carry the
        // trait (`crate::deep_equality`).
        let deep_equality = crate::deep_equality::DeepEquality::plan(mir, reference_classes);
        if deep_equality.reaches_view_record() {
            demand.add(Need::Unknown);
        }
        if deep_equality.has_impls() {
            demand.add(Need::DeepEq);
        }
        // A JavaScript body throws the carrier's values, a Python one an exception.
        if demand.has(Need::Generator) && !crate::stdlib::is_python(mir) {
            demand.add(Need::Unknown);
        }
        demand.close();
        // A method taken as a value runs on the receiver its call names, where
        // some call, a closure's included, names one.
        if demand.has(Need::ThisChannel) && smelt_mir::this_channel::takes_a_method_as_a_value(mir)
        {
            demand.add(Need::MethodReceivers);
        }
        let is_typed_dict = |class: &smelt_mir::MirClass| {
            let mut protocols = class.protocols.iter();
            protocols
                .any(|protocol| matches!(protocol, smelt_mir::MirClassProtocol::PyTypedDict { .. }))
        };
        if demand.has(Need::PyValue) && mir.classes.iter().any(is_typed_dict) {
            demand.add(Need::PyTypedDict);
        }
        // A view that no static type names is the runtime's own.
        if demand.has(Need::PyDictView) && demand.has(Need::PyValue) {
            demand.add(Need::PyValueMethods);
        }
        // Only a program that names `SystemExit` ends with a status of its own.
        let names_exit = mir.symbols.lookup_rendered("SystemExit", "SystemExit");
        if demand.has(Need::PyException) && names_exit.is_some() {
            demand.add(Need::PyExit);
        }
        // A class converts itself under a directive by its own methods. What
        // its own type cannot draw or convert is erased, which only a program
        // with the carrier has.
        if demand.has(Need::InspectStyles) {
            let (erased, throws) = crate::emitter::conversion_needs(mir);
            if erased {
                demand.add(Need::Unknown);
            }
            if throws {
                demand.add(Need::PanicRoute);
            }
        }
        if demand.has(Need::InspectStyles) && demand.has(Need::Unknown) {
            demand.add(Need::ConsoleFormatObject);
        }
        // `%j` of a bigint throws.
        if demand.has(Need::ConsoleFormat) && demand.has(Need::BigInt) {
            demand.add(Need::PanicRaise);
        }
        demand.close();
        // With the carrier, every concrete union in the type table gets its
        // enum (`emitter::union::emit_union_definitions`: the emitter derives
        // unions no position holds), and each enum is written against what its
        // arms are. So the types inside every union count too.
        if demand.has(Need::Unknown) {
            // An erased value read as an `int32` is checked by the trait.
            if mir
                .types
                .lookup(&Type::FixedInt(smelt_hir::IntWidth::I32))
                .is_some()
            {
                demand.add(Need::Int32Values);
            }
            let with_unions = ReachableTypes::of_with_unions(mir);
            demand.scan_types(mir, &with_unions);
            demand.close();
        }
        // The `SmeltPyTyped` impl of a generic class prints and compares the
        // values of its type parameters. A view gives its dictionary to a name of
        // no static type, also one a generic function made.
        if demand.has(Need::PyValue)
            && (mir
                .classes
                .iter()
                .any(|class| !class.type_params.is_empty())
                || demand.has(Need::PyDictView) && has_type_parameters(mir))
        {
            demand.add(Need::PyTypedParams);
        }
        // A dict whose key space is neither a JS map's nor a record's renders as
        // `indexmap::IndexMap`: a leaf need, added after the closure.
        if reachable.ids().any(|id| {
            matches!(mir.types.get(id), Some(Type::Dict(key, _)) if smelt_mir::shared_storage::dict_renders_as_index_map(&mir.types, *key))
        }) || demand.has(Need::PyCollections)
        {
            // The `collections` mappings and `Counter` keep their entries in
            // an `IndexMap` too.
            demand.add(Need::DepIndexMap);
        }
        // `console` absorbs the failed writes of one turn of the event loop
        // (`SmeltOutputErrors`); a program without one has a single turn. A
        // leaf need too.
        if demand.has(Need::ConsoleLine) && demand.has(Need::Timers) {
            demand.add(Need::OutputErrors);
        }
        demand
    }

    /// The demand of a program that needs exactly `needs`, closed over
    /// [`REQUIRES`]: what the per-need closure check renders.
    pub(crate) fn closed_over(needs: &[Need]) -> Self {
        let mut demand = Self::default();
        for need in needs {
            demand.add(*need);
        }
        demand.close();
        demand
    }

    /// Records `need` alone, unclosed, for a test of the bit layout.
    #[cfg(test)]
    pub(crate) const fn add_for_test(&mut self, need: Need) {
        self.add(need);
    }

    /// This demand with `need` and everything it requires.
    #[must_use]
    pub(crate) fn with_need(mut self, need: Need) -> Self {
        self.add(need);
        self.close();
        self
    }

    /// Every need of `self` or of `other`.
    #[must_use]
    pub(crate) fn union(self, other: Self) -> Self {
        let [low, middle, high] = self.needs;
        let [other_low, other_middle, other_high] = other.needs;
        Self {
            needs: [low | other_low, middle | other_middle, high | other_high],
        }
    }

    /// Whether the program demands `need`.
    #[must_use]
    pub(crate) const fn has(&self, need: Need) -> bool {
        let [low, middle, high] = self.needs;
        let held = match word(need) {
            0 => low,
            1 => middle,
            _ => high,
        };
        held & bit(need) != 0
    }

    /// The proof that the program demands `need`, which the emitter needs to
    /// write that family's runtime text.
    ///
    /// # Errors
    ///
    /// When the scan did not predict `need`: the use would name runtime items
    /// the crate does not carry, so it fails here, at the emit site that asked,
    /// rather than as an undefined symbol in the finished crate.
    pub(crate) fn require(&self, need: Need) -> Result<Demanded, crate::EmitError> {
        if self.has(need) {
            Ok(Demanded { _need: need })
        } else {
            Err(crate::EmitError::new(format!(
                "internal: the emitter wrote a use of the `{need:?}` runtime family, which the runtime demand scan did not predict"
            )))
        }
    }

    /// The proof that the program carries the erased runtime carrier, which
    /// [`crate::emitter`]'s carrier templates take. See [`Self::require`].
    ///
    /// # Errors
    ///
    /// When the scan did not predict an erased value.
    pub(crate) fn carrier(&self) -> Result<CarrierUse, crate::EmitError> {
        self.require(Need::Unknown)
            .map(|_| CarrierUse { _proof: () })
    }

    /// The word of the bitset that holds `need`'s bit. [`word`] is 0, 1 or 2 (the
    /// assertion at [`DEMAND_WORDS`] bounds [`Need::ALL`]), so the destructured
    /// words need no panicking index.
    const fn word_mut(&mut self, need: Need) -> &mut u128 {
        let [low, middle, high] = &mut self.needs;
        match word(need) {
            0 => low,
            1 => middle,
            _ => high,
        }
    }

    /// Records `need` as demanded.
    const fn add(&mut self, need: Need) {
        *self.word_mut(need) |= bit(need);
    }

    /// Withdraws `need`.
    const fn remove(&mut self, need: Need) {
        *self.word_mut(need) &= !bit(need);
    }

    /// Records what one body of `language` demands, resolving
    /// [`Need::TextSplit`] by that language.
    fn scan_body_in(
        &mut self,
        language: smelt_hir::Language,
        mir: &Mir,
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
        return_ty: smelt_hir::TypeId,
    ) {
        if asks_type_argument(mir, locals, blocks, return_ty)
            || (language == smelt_hir::Language::Python && compares_type_param(mir, locals, blocks))
            || (self.has(Need::PyWide) && copies_type_param(mir, locals, blocks))
        {
            self.add(Need::PyTypedParams);
        }
        // Every loop over a collection is checked, also one that never takes a second step.
        if language == smelt_hir::Language::Python
            && assigned_values(blocks).any(|value| matches!(value, Rvalue::CollectionNext { .. }))
        {
            self.add(Need::PyWalk);
        }
        let asked = crate::generic_inspection::absences_asked_of_params(mir, locals, blocks);
        if asked.any {
            self.add(Need::NullishTest);
        }
        if asked.tells_apart && language != smelt_hir::Language::Python {
            self.add(Need::NullTest);
        }
        self.scan_body(mir, locals, blocks, return_ty);
        if tells_of_a_system_call(mir, blocks) {
            self.add(Need::PyOsError);
        }
        self.scan_operands(language, mir, locals, blocks);
        if self.has(Need::TextSplit) {
            self.remove(Need::TextSplit);
            if language != smelt_hir::Language::Python {
                self.add(Need::DepRegress);
            }
        }
    }

    /// Records what the operands a body reads demand beyond their types.
    ///
    /// A constant operand has no type id, so [`ReachableTypes`] cannot see it:
    /// a symbol literal is a `SmeltSymbol`, a bigint literal a `SmeltBigInt`, a
    /// Python `int` literal the arbitrary-precision `int` runtime,
    /// and a JavaScript string literal a `JsString` (a Python one is a plain
    /// `String`). A class method read as a value (`const f = obj.method`) is a
    /// closure over the receiver that the erased call ABI invokes with its
    /// arguments as erased values ([`class_method_read_as_value`]), and a class
    /// value read with a run-time key (`raw[key]`) is looked up on its erased
    /// view ([`class_read_with_a_runtime_key`]).
    fn scan_operands(
        &mut self,
        language: smelt_hir::Language,
        mir: &Mir,
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
    ) {
        let mut constant = |operand: &Operand| self.scan_operand(language, mir, locals, operand);
        for block in blocks {
            for statement in &block.statements {
                statement.reads(|read| {
                    if let Read::Operand(operand) = read {
                        constant(operand);
                    }
                });
            }
            if let Some(terminator) = &block.terminator {
                terminator.reads(&mut constant);
            }
        }
    }

    /// Records what one operand demands (see [`Self::scan_operands`]),
    /// including the index operand of an indexed place it reads
    /// (`iterable[Symbol.iterator]` reads a symbol constant there).
    fn scan_operand(
        &mut self,
        language: smelt_hir::Language,
        mir: &Mir,
        locals: &[LocalDecl],
        operand: &Operand,
    ) {
        let value = match operand {
            Operand::Copy(place) | Operand::Move(place) => {
                // The read is typed through the erased answer, wherever it
                // stands: assigned, passed or returned (`return c.json`). A
                // program with no other erased value has none otherwise.
                if class_method_read_as_value(mir, locals, place) {
                    self.add(Need::ErasedAnswer);
                }
                if class_read_with_a_runtime_key(mir, locals, place) {
                    self.add(Need::Unknown);
                }
                // An erased value may be a function, whose closure records its
                // own `length` and `name`. A program that never reads one pays
                // nothing.
                if operand_reads_erased_field(mir, locals, operand, "length") {
                    self.add(Need::FunctionLengths);
                }
                if operand_reads_erased_field(mir, locals, operand, "name") {
                    self.add(Need::FunctionNames);
                }
                match place {
                    Place::Index { base, index, .. } => {
                        if indexes_a_bigint_view(mir, locals, *base) {
                            self.add(Need::BigInt);
                        }
                        self.scan_operand(language, mir, locals, index);
                    }
                    Place::Global {
                        projection: smelt_mir::GlobalProjection::Index { index, .. },
                        ..
                    } => self.scan_operand(language, mir, locals, index),
                    Place::Local(_) | Place::Field { .. } | Place::Global { .. } => {}
                }
                return;
            }
            Operand::Const(value) => value,
        };
        if let Constant::String(key) = value
            && smelt_stdlib::host_object::is_boxed_primitive_marker(key)
        {
            self.add(Need::BoxedPrimitives);
        }
        match value {
            Constant::Symbol(_) => self.add(Need::Symbol),
            Constant::Variant(..) => self.add(Need::Variants),
            Constant::BigInt(_) => self.add(Need::BigInt),
            Constant::String(text)
                if language == smelt_hir::Language::Python && text.contains("\\N{") =>
            {
                self.add(Need::PyCharacterNames);
            }
            // A Python `int` literal is the arbitrary-precision `int` runtime.
            Constant::PyInt(_) => self.add(Need::PyInt),
            Constant::String(_) | Constant::StringUnits(_)
                if language != smelt_hir::Language::Python =>
            {
                self.add(Need::JsString);
            }
            // JavaScript's `null` literal is a `JsNull`.
            Constant::None if language != smelt_hir::Language::Python => self.add(Need::JsNull),
            Constant::String(_)
            | Constant::StringUnits(_)
            | Constant::Bool(_)
            | Constant::Int(_)
            | Constant::Float(_)
            | Constant::Undefined
            | Constant::None => {}
        }
    }

    /// Follows [`REQUIRES`] to a fixed point.
    fn close(&mut self) {
        loop {
            let before = self.needs;
            for (need, requires) in REQUIRES {
                if self.has(*need) {
                    for required in *requires {
                        self.add(*required);
                    }
                }
            }
            // A typed structured clone of a record that keeps undeclared JSON
            // properties copies those erased values with the erased helper. So does one of a
            // dictionary that has a value of another type, and an error.
            if (self.has(Need::JsonExtras)
                || self.has(Need::Error)
                || self.has(Need::Strays)
                || self.has(Need::MixedEntries))
                && self.has(Need::StructuredCloneTyped)
            {
                self.add(Need::StructuredClone);
            }
            // The store of any entry or member is a `SmeltJsMap` or `SmeltJsSet`, and
            // what it is asked is what an array's view is.
            if crate::runtime_prelude::has_live_containers(self) {
                self.add(Need::JsKeyed);
                self.add(Need::LiveArrays);
                if self.has(Need::StructuredCloneTyped) {
                    self.add(Need::StructuredClone);
                }
            }
            if self.needs == before {
                return;
            }
        }
    }

    /// Records what the shape of the program's declarations demands.
    fn scan_declarations(&mut self, mir: &Mir) {
        if crate::container_classes::some_class_is_tagged(mir) {
            self.add(Need::ClassTags);
        }
        if !mir.container_classes.is_empty() {
            self.add(Need::ContainerClasses);
        }
        if !mir.accessor_fields.is_empty() {
            self.add(Need::Accessors);
        }
        if !mir.presence_fields.is_empty() {
            self.add(Need::Presence);
        }
        if !mir.json_extras_records.is_empty() {
            self.add(Need::JsonExtras);
        }
        // A per-evaluation class's statics frame erases to a class value
        // (`emitter::statics_frame`), whose static hooks, enumerable view and
        // `instanceof` need the class-value runtime.
        if mir.classes.iter().any(|class| class.statics_of.is_some()) {
            self.add(Need::EvaluationClasses);
        }
        // The constructor of an error class writes the `stack` (`emitter::errors`).
        let has_stack = |class: &smelt_mir::MirClass| {
            (class.fields.iter()).any(|field| mir.symbols.get(field.name) == Some("stack"))
                && smelt_mir::presence::has_built_in_base(mir, class)
        };
        if mir.classes.iter().any(has_stack) {
            self.add(Need::ErrorStack);
        }
        if mir
            .classes
            .iter()
            .any(|class| !class.own_methods.is_empty())
        {
            self.add(Need::OwnMethods);
        }
        for function in &mir.functions {
            if function.language == smelt_hir::Language::Python {
                self.add(Need::PythonNumberFormat);
                // A container `print` may show is drawn by Python's `repr`.
                if function.locals.iter().any(|local| {
                    matches!(
                        mir.types.get(local.ty),
                        Some(Type::List(_) | Type::Tuple(_) | Type::Dict(_, _) | Type::Set(_))
                    )
                }) {
                    self.add(Need::PyRepr);
                }
            }
            if function.is_generator {
                self.add(Need::Generator);
            }
            // A key-bounded type parameter (`K extends PropertyKey`) lifts with
            // the `SmeltToPropKey` bound, which the symbol tier defines
            // (`bound_traits::constraint_is_property_key`).
            if function
                .type_params
                .iter()
                .any(|param| crate::bound_traits::constraint_is_property_key(mir, param.constraint))
            {
                self.add(Need::Symbol);
            }
            if function.can_throw {
                self.add(Need::PanicRoute);
            }
            if function.is_test {
                self.add(Need::TestRunner);
            }
            if function.is_async {
                let is_main = mir.symbols.get(function.name) == Some("main");
                // The test runner starts an async test or scope hook on its
                // own runtime.
                if function.is_test || is_main || crate::test_plan::is_plan_step(mir, function) {
                    self.add(Need::DepTokio);
                }
                // An async module body ends by running the event loop to idle,
                // which is the timer helpers' own run-until-idle entry.
                if is_main && !function.is_test {
                    self.add(Need::Timers);
                }
            }
        }
        for closure in &mir.closures {
            if !closure.captures.is_empty() {
                self.add(Need::SharedCaptures);
            }
            if closure.is_generator {
                self.add(Need::Generator);
            }
            if closure.can_throw {
                self.add(Need::PanicRoute);
            }
        }
    }

    /// Records what the types the program can spell demand
    /// ([`ReachableTypes`]): a type interned only for a comparison or an
    /// erasure record renders nowhere, so it demands nothing.
    fn scan_types(&mut self, mir: &Mir, reachable: &ReachableTypes) {
        if a_set_holds_both_absences(mir, reachable) {
            self.add(Need::NestedAbsence);
        }
        let one_set_storage = a_set_is_generic_over_its_members(mir, reachable);
        if one_set_storage {
            self.add(Need::OneSetStorage);
        }
        let record_keys = crate::record_keys::RecordKeys::of(mir);
        for ty in reachable.ids().filter_map(|id| mir.types.get(id)) {
            if let Type::Dict(key, _) | Type::JsMap(key, _) = ty
                && matches!(mir.types.get(*key), Some(Type::Optional(..)))
            {
                self.add(Need::OptionalKeys);
            }
            if holds_nested_container(mir, ty) {
                self.add(Need::NestedContainers);
            }
            match ty {
                // Unions render as the carrier, and a dict literal can erase its
                // entries without interning `Unknown`. A deferred `T[K]` the
                // frontend left unevaluated renders as the carrier too
                // (`emitter::backend_erasure`).
                Type::Unknown | Type::Never | Type::Union(_) | Type::IndexedAccess { .. } => {
                    // A Python union is its enum (`members_equality`).
                    let is_typed = matches!(ty, Type::Union(_)) && crate::stdlib::is_python(mir);
                    if !is_typed {
                        self.add(Need::Unknown);
                    }
                    // A Python union of numbers is a key by its exact value, an
                    // `int` whatever its arms are.
                    if let Type::Union(arms) = ty
                        && has_python(mir)
                        && arms.iter().any(|arm| {
                            crate::int_enums::member_data(mir, *arm) == Some(PyEnumData::Int)
                        })
                    {
                        self.add(Need::PyNumberKey);
                    }
                }
                Type::GeneratorResult { .. } => self.add(Need::IteratorResult),
                Type::Class { name, .. } => {
                    if crate::classes::class_name_renders_erased(mir, *name) {
                        self.add(Need::Unknown);
                    }
                    if let Some(class) = stdlib_class_of_class_symbol(mir, *name) {
                        self.add_stdlib_class(class);
                        // `ArrayBuffer` storage is built through the
                        // carrier's constructors (`emitter::typed_array`).
                        if class == StdlibClass::ArrayBuffer {
                            self.add(Need::Unknown);
                        }
                    }
                }
                Type::Set(item) => {
                    // A `Set` of non-primitives is `SmeltJsSet`, whose membership
                    // asks each one's `SmeltKey`. In JavaScript only a
                    // function has one that its erasure does not decide.
                    if !one_set_storage && module_hash_set_key_safe(mir, *item) {
                        self.add(Need::PrimSet);
                    } else if matches!(mir.types.get(*item), Some(Type::Function(_)))
                        || crate::stdlib::is_python(mir)
                            && crate::class_keys::key_is_typed(mir, *item)
                    {
                        self.add(Need::JsKeyed);
                        self.function_keys(mir, *item);
                    } else {
                        self.add(Need::Unknown);
                    }
                }
                // `SmeltJsMap` and `SmeltFuture` live in the carrier's block.
                Type::JsMap(_, _) | Type::Future(_) => self.add(Need::Unknown),
                Type::List(item) => {
                    self.add(Need::SmeltList);
                    // An erased array is a live view of the typed one.
                    self.add(Need::LiveArrays);
                    if matches!(mir.types.get(*item), Some(Type::TypeParam { .. })) {
                        self.add(Need::ErasedListAlias);
                    }
                }
                Type::BigInt => self.add(Need::BigInt),
                Type::PyInt => self.add(Need::PyInt),
                Type::PyValue => self.add(Need::PyValue),
                // A JavaScript string is a `JsString` wherever it is spelled.
                Type::String => self.add(Need::JsString),
                Type::Tuple(items) if items.len() >= 3 => self.add(Need::WideTuple),
                Type::Symbol | Type::PropKey => self.add(Need::Symbol),
                Type::Variants(_) => self.add(Need::Variants),
                Type::Dict(key, _) if record_keys.use_smelt_record(&mir.types, *key) => {
                    self.add(Need::Record);
                }
                // The bounds of a parameter that keys a record name its trait.
                Type::TypeParam { name } if record_keys.contains(*name) => {
                    self.add(Need::Record);
                }
                // A dict keyed by identity or SameValueZero is a `SmeltJsMap`
                // of typed keys and values.
                Type::Dict(key, _) if smelt_mir::shared_storage::dict_key_uses_js_key_map(&mir.types, *key) => {
                    self.add(if crate::class_keys::key_is_typed(mir, *key) {
                        Need::JsKeyed
                    } else {
                        Need::Unknown
                    });
                    self.function_keys(mir, *key);
                }
                Type::Generator { is_async, .. } => self.add(if *is_async {
                    Need::Generator
                } else {
                    Need::IteratorResult
                }),
                Type::Optional(inner, absence) => {
                    if *absence == smelt_hir::Absence::Null {
                        self.add(Need::NullCodec);
                    }
                    if matches!(mir.types.get(*inner), Some(Type::Unknown))
                        || matches!(
                            mir.types.get(
                                smelt_hir::type_normalize::peel_optional(&mir.types, *inner).0
                            ),
                            Some(Type::Unknown)
                        )
                    {
                        self.add(Need::OptionalUnknownRead);
                    }
                }
                Type::Function(function) => {
                    if function.may_throw {
                        self.add(Need::PanicRoute);
                    }
                    if function_is_erased_shape(mir, function) {
                        self.add(Need::ErasedFunction);
                    }
                    // An argument list in the rest slot (`(...args: A) => R`,
                    // Rule A of `docs/design/variadic-callable-generics.md`)
                    // is instantiated at the caller's argument tuple, of any
                    // arity, which no type of the program spells.
                    if crate::generic_bindings::argument_list_slot(mir, function).is_some() {
                        self.add(Need::WideTuple);
                    }
                }
                Type::None(smelt_hir::Absence::Null | smelt_hir::Absence::Declined) => self.add(Need::JsNull),
                // Nothing beyond the always-emitted core: a scalar, a type
                // parameter, the unit, a dict that is no record, a tuple
                // narrower than three.
                Type::Bool
                | Type::Int
                | Type::Float
                | Type::FixedInt(_)
                | Type::PyStr
                | Type::TypeParam { .. }
                // A mapped type demands what its base does, scanned on its own.
                | Type::Mapped(_)
                | Type::None(smelt_hir::Absence::Undefined)
                | Type::Dict(..)
                | Type::Tuple(_) => {}
            }
        }
    }

    /// Records what a key of type `ty` is found by where it is, or holds, a
    /// function: which one it is.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn function_keys(&mut self, mir: &Mir, ty: smelt_hir::TypeId) {
        let holds_function = mir.types.search(ty, |_, kind| match kind {
            Type::Function(_) => Step::Found,
            Type::Mapped(_) | Type::Optional(..) | Type::Tuple(_) | Type::Union(_) => Step::Into,
            _ => Step::Past,
        });
        if holds_function {
            self.add(Need::FunctionIdentity);
        }
    }

    /// Records the host family a stdlib class belongs to.
    fn add_stdlib_class(&mut self, class: StdlibClass) {
        if class.is_blob_runtime_type() {
            self.add(Need::Blob);
        }
        // `StdlibClass` is `#[non_exhaustive]`, so its own crate classifies
        // every class (`StdlibClass::runtime`); this match over the answer is
        // exhaustive, so a new block cannot be silently skipped here.
        match class.runtime() {
            ClassRuntime::Headers => self.add(Need::Headers),
            ClassRuntime::PyException => self.add(Need::PyException),
            ClassRuntime::PyExceptionContext => self.add(Need::PyExceptionContext),
            ClassRuntime::PyExceptionClass => self.add(Need::PyExceptionClass),
            ClassRuntime::PyCollections => self.add(Need::PyCollections),
            ClassRuntime::PyRange => self.add(Need::PyRange),
            ClassRuntime::PyRangeObject => self.add(Need::PyRangeObject),
            ClassRuntime::PyBytes => self.add(Need::PyBytes),
            ClassRuntime::PyPath => self.add(Need::PyPath),
            ClassRuntime::PyFile => self.add(Need::PyFile),
            ClassRuntime::PyBinaryFile => {
                self.add(Need::PyFile);
                self.add(Need::PyBytes);
            }
            ClassRuntime::PyRe => self.add(Need::PyRe),
            ClassRuntime::PyArgparse => self.add(Need::PyArgparse),
            ClassRuntime::PyProcess => self.add(Need::PyProcess),
            ClassRuntime::PyTemporary => self.add(Need::PyTemporary),
            ClassRuntime::PyTuple => self.add(Need::PyTuple),
            ClassRuntime::PyFrozenSet => self.add(Need::PyFrozenSet),
            ClassRuntime::PyDictView => self.add(Need::PyDictView),
            ClassRuntime::Response => self.add(Need::Response),
            ClassRuntime::Request => self.add(Need::Request),
            ClassRuntime::EventEmitter => self.add(Need::EventEmitter),
            ClassRuntime::Sqlite => self.add(Need::Sqlite),
            ClassRuntime::HttpServer => self.add(Need::HttpServer),
            ClassRuntime::UrlSearchParams => self.add(Need::UrlSearchParams),
            ClassRuntime::Date => self.add(Need::Date),
            ClassRuntime::Url => self.add(Need::Url),
            ClassRuntime::Error => self.add(Need::Error),
            ClassRuntime::Abort => self.add(Need::Abort),
            ClassRuntime::CryptoKey => self.add(Need::CryptoKey),
            ClassRuntime::HostConstructor => self.add(Need::HostConstructor),
            ClassRuntime::FormData => self.add(Need::FormData),
            ClassRuntime::TextEncoder => self.add(Need::TextEncoder),
            ClassRuntime::TextDecoder => self.add(Need::TextDecoder),
            ClassRuntime::DateTimeFormat => self.add(Need::DateFormat),
            ClassRuntime::ByteArray => self.add(Need::ByteArray),
            ClassRuntime::DataView => {
                self.add(Need::ByteArray);
                self.add(Need::DataView);
            }
            ClassRuntime::NodeHash => self.add(Need::NodeHash),
            ClassRuntime::RegExp => {
                self.add(Need::DepRegress);
                self.add(Need::RegexpValues);
            }
            ClassRuntime::Carried => {}
        }
    }

    /// Records what one function or closure body demands.
    fn scan_body(
        &mut self,
        mir: &Mir,
        locals: &[LocalDecl],
        blocks: &[BasicBlock],
        return_ty: smelt_hir::TypeId,
    ) {
        if locals
            .iter()
            .any(|local| local.init == smelt_mir::LocalInit::MaybeUnbound)
        {
            self.add(Need::Binding);
        }
        for block in blocks {
            for statement in &block.statements {
                self.scan_statement(mir, locals, statement);
            }
            if let Some(terminator) = &block.terminator {
                self.scan_terminator(mir, locals, terminator);
                if host_flow_coerces_to_collection(mir, locals, terminator, return_ty)
                    || logs_a_value_holding_a_function(mir, locals, terminator)
                    || logs_a_match(mir, locals, terminator)
                {
                    self.add(Need::Unknown);
                }
                if logs_a_value_where(locals, terminator, |ty| may_hold_a_function(mir, ty)) {
                    self.add(Need::FunctionNames);
                }
                // Python's `print` writes `str(value)` through `SmeltPyRepr`
                // (`emitter::console_inspect`'s `console_value`).
                if let Terminator::Call {
                    callee: Callee::Builtin(smelt_mir::BuiltinFn::ConsoleLog { absent, .. }),
                    ..
                } = terminator
                {
                    if *absent == smelt_mir::AbsentSpelling::None {
                        self.add(Need::PyRepr);
                        self.add(Need::PyPrint);
                    } else {
                        self.add(Need::ConsoleLine);
                    }
                }
                if let Terminator::Call {
                    callee: Callee::Builtin(smelt_mir::BuiltinFn::ConsoleLog { args: read, .. }),
                    args,
                    ..
                } = terminator
                    && *read != ConsoleArgs::Printed
                {
                    self.add(Need::ConsoleFormat);
                    let spread = *read == ConsoleArgs::Spread;
                    if args
                        .iter()
                        .any(|arg| !is_scalar_argument(mir, locals, arg, spread))
                    {
                        self.add(Need::InspectStyles);
                    }
                }
                // What a decorator printed when Python ran it, written again.
                if let Terminator::Call {
                    callee:
                        Callee::Builtin(
                            smelt_mir::BuiltinFn::ConsoleWrite
                            | smelt_mir::BuiltinFn::ConsoleErrorWrite,
                        ),
                    ..
                } = terminator
                {
                    self.add(Need::PyPrint);
                }
                // A class value returned at `string` is its string conversion,
                // which goes through the erased form.
                if let Terminator::Return(operand) = terminator
                    && matches!(mir.types.get(return_ty), Some(Type::String | Type::PyStr))
                    && operand_is_class_local(mir, locals, operand)
                {
                    self.add(Need::Unknown);
                }
            }
        }
    }

    /// Records what one statement demands, including facts that need the body's
    /// local declarations to answer.
    fn scan_statement(&mut self, mir: &Mir, locals: &[LocalDecl], statement: &Statement) {
        let Some(value) = statement.value() else {
            return;
        };
        // The object keeps what its type does not declare as an erased value.
        if let Statement::AssignPlace { place, .. } = statement
            && class_with_a_text_key(mir, locals, place)
        {
            self.add(Need::KeptKeys);
        }
        let dest = match statement {
            Statement::Assign { dest, .. }
            | Statement::AssignPlace {
                place: Place::Local(dest),
                ..
            } => Some(*dest),
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        };
        self.scan_value(mir, locals, dest, value);
    }

    /// Records what evaluating `value` demands, whether a statement holds it or
    /// a call terminator does because it can throw. `dest` is the local it is
    /// assigned to, if it is one.
    fn scan_value(
        &mut self,
        mir: &Mir,
        locals: &[LocalDecl],
        dest: Option<LocalId>,
        value: &Rvalue,
    ) {
        self.scan_rvalue(value);
        // What a Python conversion needs depends on its two types
        // (`emitter::carrier_use`).
        if matches!(value, Rvalue::UnknownCast { .. }) && !crate::stdlib::is_python(mir) {
            self.add(Need::Unknown);
        }
        self.scan_loose_equality(mir, locals, value);
        self.scan_list_order(mir, locals, value);
        self.scan_js_order(mir, locals, value);
        if let Rvalue::ExternalClassInstance { class, args } = value
            && regexp_literal(mir, *class, args).is_some()
        {
            self.add(Need::RegexpLiterals);
        }
        self.scan_optional_typeof(mir, locals, value);
        // The number of an object is that of its text, which the program may
        // hold nowhere else.
        if let Rvalue::PrimitiveCast {
            op: smelt_hir::PrimitiveCastOp::ToJsNumber | smelt_hir::PrimitiveCastOp::NumberOfAny,
            operand,
        } = value
            && crate::place_types::operand_ty(mir, locals, operand)
                .is_some_and(|ty| has_number_by_text(mir, ty))
        {
            self.add(Need::JsString);
        }
        if let Rvalue::StringSplit {
            separator: pattern, ..
        }
        | Rvalue::StringReplace { pattern, .. }
        | Rvalue::GlobalPattern { pattern, .. } = value
            && crate::place_types::operand_ty(mir, locals, pattern)
                .is_some_and(|ty| pattern_may_be_erased(mir, ty))
        {
            self.add(Need::HeldRegexp);
        }
        if let Rvalue::RegexReplaceCallback { pattern, .. } = value
            && !crate::place_types::operand_ty(mir, locals, pattern)
                .is_some_and(|ty| mir.types.get(ty).is_some_and(Type::is_text))
        {
            self.add(Need::DepRegress);
        }
        if let Rvalue::Use(operand) = value
            && let Some(dest_ty) = dest.and_then(|local| local_type(locals, local))
            && host_value_coerces_to_collection(mir, locals, operand, dest_ty)
        {
            self.add(Need::Unknown);
        }
        // A program that reaches a class prototype reflectively can call the
        // methods the prototype carries (docs/design/class-prototypes.md,
        // section 7). Only such a program pays for them: a class read only
        // through its static type never needs its methods by runtime name.
        if !mir.classes.is_empty() && !self.has(Need::ClassPrototypeMethods) {
            let reflects = matches!(
                value,
                Rvalue::PrototypeSentinel { .. }
                    | Rvalue::ObjectFromPrototype { .. }
                    | Rvalue::SetPrototypeOf { .. }
            );
            let mut reads_prototype = false;
            value.reads(|operand| {
                reads_prototype |= operand_reads_erased_field(mir, locals, operand, "prototype");
            });
            if reflects || reads_prototype {
                self.add(Need::ClassPrototypeMethods);
            }
        }
        // A `length` read off a function value may reach it through an adapter
        // built for another signature, so the closure records its own.
        if let Rvalue::Len { operand } = value
            && crate::place_types::operand_ty(mir, locals, operand)
                .is_some_and(|ty| matches!(mir.types.get(ty), Some(Type::Function(_))))
        {
            self.add(Need::FunctionLengths);
        }
        // A type settles `x instanceof Object` for every value but an erased one.
        if let Rvalue::InstanceOf { class, .. } = value
            && !mir.has_class(*class)
            && mir.symbols.get(*class) == Some("Object")
        {
            self.add(Need::InstanceOfObject);
        }
        // `flat` walks erased values with `smelt_flat_erased` wherever the
        // nested shape is only known at run time (an erased receiver, a list
        // of `unknown`, a union with array arms). A statically shaped flat
        // never calls it; demanding it there only emits an unused function.
        if matches!(value, Rvalue::ListFlat { .. }) {
            self.add(Need::ErasedFlat);
        }
        // A Python sort with a key, or over items Python orders only
        // partially (floats), runs `CPython`'s own algorithm (`py_sort.rs`).
        if let Some(sort_dest) = dest
            && python_sort_follows_cpython(mir, locals, sort_dest, value)
        {
            self.add(Need::PySort);
        }
        if let Rvalue::ConsoleText {
            directive,
            value: argument,
        } = value
        {
            let ty = crate::place_types::operand_ty(mir, locals, argument);
            let is = |wanted: fn(&smelt_hir::TypeInterner, smelt_hir::TypeId) -> bool| {
                ty.is_some_and(|found| wanted(&mir.types, found))
            };
            if !is_scalar_argument(mir, locals, argument, false) {
                self.add(Need::InspectStyles);
            }
            if !is(crate::emitter::is_format_object)
                || !crate::emitter::is_drawn_directive(*directive)
            {
                self.add(Need::ConsoleFormat);
            }
        }
        // A `JSON.stringify` typed `string | undefined` answers through the
        // helper that maps a value with no JSON text to `undefined`.
        if matches!(value, Rvalue::JsonStringify { .. })
            && dest
                .and_then(|local| local_type(locals, local))
                .is_some_and(|ty| matches!(mir.types.get(ty), Some(Type::Optional(..))))
        {
            self.add(Need::JsonStringifyValue);
        }
        if let Rvalue::OptionalCoalesce { optional, .. } = value
            && crate::place_types::operand_ty(mir, locals, optional).is_none_or(|ty| {
                let (base, ..) = smelt_hir::type_normalize::peel_optional(&mir.types, ty);
                matches!(mir.types.get(base), Some(Type::TypeParam { .. }))
            })
        {
            self.add(Need::NullishTest);
        }
        // A default of a type parameter asks whether its value is `undefined`,
        // and so do `??` and a default of a union with one in an arm.
        let is_param =
            |ty: smelt_hir::TypeId| matches!(mir.types.get(ty), Some(Type::TypeParam { .. }));
        if let Rvalue::OptionalDefault { optional, .. } | Rvalue::OptionalCoalesce { optional, .. } =
            value
            && crate::place_types::operand_ty(mir, locals, optional).is_none_or(|ty| {
                let (base, ..) = smelt_hir::type_normalize::peel_optional(&mir.types, ty);
                matches!(value, Rvalue::OptionalDefault { .. }) && is_param(base)
                    || matches!(mir.types.get(base), Some(Type::Union(arms))
                        if arms.iter().any(|arm| is_param(*arm)))
            })
        {
            self.add(Need::Unknown);
        }
        if let Rvalue::DictAssign { target, .. } = value
            && operand_is_erased_local(mir, locals, target)
        {
            self.add(Need::UnknownAssign);
        }
        // `Object.assign(dictionary, source)` reads the keys of a source that
        // is no dictionary through its erased object form
        // (`map::dict_assign_expr`).
        if let Rvalue::DictAssign { sources, .. } = value
            && sources
                .iter()
                .filter_map(Operand::local)
                .filter_map(|local| locals.get(usize::try_from(local.0).ok()?))
                .any(|decl| !matches!(mir.types.get(decl.ty), Some(Type::Dict(..))))
        {
            self.add(Need::Unknown);
        }
        // A call of a function with the elements of a list (`f.apply(x, list)`)
        // hands each over as the erased value it is until its place is known.
        if matches!(value, Rvalue::ClosureCallSpread { .. }) {
            self.add(Need::Unknown);
        }
        // A narrowing read of `T | undefined` at a type parameter that renders
        // erased goes through the same helper as one at `unknown`.
        if let Rvalue::Use(read) = value
            && let Some(narrowed) = dest
            && read
                .local()
                .is_some_and(|source| reads_optional_at_type_param(mir, locals, narrowed, source))
        {
            self.add(Need::OptionalUnknownRead);
        }
        // A read that can produce a prototype METHOD off an erased value (a
        // modeled method name, `call`/`apply`/`bind`, or a dynamic key) yields
        // a function that takes its receiver from the call, so the program
        // carries the receiver channel and every erased call installs one.
        if !self.has(Need::ThisChannel) {
            value.reads(|operand| {
                if operand_may_read_prototype_method(mir, locals, operand) {
                    self.add(Need::ThisChannel);
                }
            });
            if let Rvalue::OptionalField { receiver, field } = value
                && receiver
                    .local()
                    .is_some_and(|base| may_hold_a_builtin(mir, locals, base))
                && names_a_prototype_method(mir, *field)
            {
                self.add(Need::ThisChannel);
            }
        }
        // The keys an untyped value has, or one of them, include the ones its kind
        // hides (`smelt_own_property_keys`).
        if matches!(
            value,
            Rvalue::DictProjection {
                op: smelt_hir::DictProjectionOp::OwnKeys | smelt_hir::DictProjectionOp::OwnNames,
                ..
            }
        ) || matches!(value, Rvalue::DictContainsKey { dict, .. }
            if operand_is_erased_local(mir, locals, dict))
        {
            self.add(Need::OwnNames);
        }
        // `json()` and friends read through the member's erased host method.
        if !self.has(Need::BodyHostMethod) {
            value.reads(|operand| {
                if let Operand::Copy(Place::Index { base, .. })
                | Operand::Move(Place::Index { base, .. }) = operand
                    && local_holds_a_body(mir, locals, *base)
                {
                    self.add(Need::BodyHostMethod);
                }
            });
        }
    }

    /// Records what one terminator demands.
    fn scan_terminator(&mut self, mir: &Mir, locals: &[LocalDecl], terminator: &Terminator) {
        // A member read can also be a terminator's own operand (`return
        // base.m`, `throw`, an awaited or switched value).
        if let Terminator::Return(operand)
        | Terminator::Throw(operand)
        | Terminator::Await {
            future: operand, ..
        }
        | Terminator::Switch { cond: operand, .. }
        | Terminator::Match {
            scrutinee: operand, ..
        } = terminator
            && operand_may_read_prototype_method(mir, locals, operand)
        {
            self.add(Need::ThisChannel);
        }
        let Terminator::Call {
            callee,
            args,
            dest,
            unwind,
            ..
        } = terminator
        else {
            return;
        };
        if let Callee::Indirect(operand) = callee
            && operand_may_read_prototype_method(mir, locals, operand)
        {
            self.add(Need::ThisChannel);
        }
        if args
            .iter()
            .any(|operand| operand_may_read_prototype_method(mir, locals, operand))
        {
            self.add(Need::ThisChannel);
        }
        // A `catch` recovers through the panic route whether or not its callee
        // can throw: a non-throwing callee can be handed a throwing closure.
        if unwind.is_some() {
            self.add(Need::PanicRoute);
        }
        if let Callee::Op(op, _) = callee {
            self.scan_value(mir, locals, Some(*dest), op);
        }
        if matches!(
            callee,
            Callee::Builtin(smelt_mir::BuiltinFn::ErasedListWriteBack)
        ) {
            self.add(Need::ErasedListWriteBack);
        }
        if matches!(
            callee,
            Callee::Builtin(
                smelt_mir::BuiltinFn::AddPrototypeMember
                    | smelt_mir::BuiltinFn::RemovePrototypeMember
                    | smelt_mir::BuiltinFn::ListedPrototypeMembers
            )
        ) {
            self.add(Need::PrototypeMembers);
        }
        if matches!(
            callee,
            Callee::Builtin(smelt_mir::BuiltinFn::AddPrototypeMember)
        ) && matches!(
            args.get(1),
            Some(Operand::Const(Constant::String(member))) if member == "toJSON"
        ) {
            self.add(Need::PrototypeToJson);
        }
        if matches!(callee, Callee::Builtin(smelt_mir::BuiltinFn::PanicThrow)) {
            self.add(Need::PanicRoute);
            self.add(Need::Unknown);
        }
    }
}

/// Whether a value of type `ty` may be an object whose number JavaScript reads
/// from its text.
fn has_number_by_text(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    match mir.types.get(mir.types.stored(ty)) {
        Some(Type::Optional(held, _)) => has_number_by_text(mir, *held),
        Some(Type::Union(arms)) => arms.iter().any(|arm| has_number_by_text(mir, *arm)),
        Some(Type::Class { .. }) => !crate::bound_traits::constraint_is_date(mir, Some(ty)),
        found => matches!(
            found,
            Some(
                Type::List(_)
                    | Type::Tuple(_)
                    | Type::Set(_)
                    | Type::JsMap(..)
                    | Type::Dict(..)
                    | Type::Function(_)
                    | Type::Future(_)
                    | Type::Generator { .. }
                    | Type::GeneratorResult { .. }
            )
        ),
    }
}

/// Whether `operand` reads a member off a local that can be a prototype method: by a
/// modeled method name, as `call`/`apply`/`bind`, or by a key only known at run time.
fn operand_may_read_prototype_method(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> bool {
    let (Operand::Copy(place) | Operand::Move(place)) = operand else {
        return false;
    };
    match place {
        Place::Field { base, field } => {
            may_hold_a_builtin(mir, locals, *base) && names_a_prototype_method(mir, *field)
        }
        Place::Index { base, index, .. } => {
            // The key given for a type parameter's value names a member the program wrote.
            matches!(
                present_type(mir, locals, *base),
                Some(Type::Unknown | Type::Union(_))
            ) && !matches!(**index, Operand::Const(_))
        }
        Place::Local(_) | Place::Global { .. } => false,
    }
}

/// Whether `local` can hold a value whose kind only the program's run tells, where it is
/// present: a method read off it is the one of that kind's prototype.
fn may_hold_a_builtin(mir: &Mir, locals: &[LocalDecl], local: LocalId) -> bool {
    matches!(
        present_type(mir, locals, local),
        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
    )
}

/// The type of `local` where it is present.
fn present_type<'a>(mir: &'a Mir, locals: &[LocalDecl], local: LocalId) -> Option<&'a Type> {
    let declared = locals.get(usize::try_from(local.0).ok()?)?;
    let held = mir.types.get(declared.ty)?;
    if let Type::Optional(present, _) = held {
        mir.types.get(*present)
    } else {
        Some(held)
    }
}

/// Whether `field` names a method of a builtin prototype, or of every function.
fn names_a_prototype_method(mir: &Mir, field: smelt_hir::Symbol) -> bool {
    mir.names
        .get(field)
        .or_else(|| mir.symbols.get(field))
        .is_some_and(|name| {
            matches!(name, "call" | "apply" | "bind")
                || smelt_stdlib::erased_array_prototype_method(name).is_some()
                || smelt_stdlib::erased_string_prototype_method(name).is_some()
                || smelt_stdlib::erased_number_prototype_method(name).is_some()
                || smelt_stdlib::ERASED_OBJECT_PROTOTYPE_METHODS.contains(&name)
        })
}

/// Whether `operand` reads `prototype` off an erased value (`C.prototype`
/// once `C` is a class value), which reaches a class prototype by name.
fn operand_reads_erased_field(
    mir: &Mir,
    locals: &[LocalDecl],
    operand: &Operand,
    name: &str,
) -> bool {
    let (Operand::Copy(Place::Field { base, field }) | Operand::Move(Place::Field { base, field })) =
        operand
    else {
        return false;
    };
    usize::try_from(base.0)
        .ok()
        .and_then(|index| locals.get(index))
        .is_some_and(|local| matches!(mir.types.get(local.ty), Some(Type::Unknown)))
        && mir.names.get(*field).or_else(|| mir.symbols.get(*field)) == Some(name)
}

/// The word of [`RuntimeDemand`]'s bitset that holds a [`Need`]'s bit: the
/// discriminant divided by 128, as a shift.
#[expect(
    clippy::as_conversions,
    reason = "a fieldless enum's discriminant has no other const conversion"
)]
const fn word(need: Need) -> usize {
    need as usize >> 7
}

/// The bit of a [`Need`] within its [`word`].
#[expect(
    clippy::as_conversions,
    reason = "a fieldless enum's discriminant has no other const conversion"
)]
const fn bit(need: Need) -> u128 {
    1_u128 << (need as u32 % 128)
}

/// Whether a function type is the one erased-callable shape: a sync function
/// whose sole parameter is a rest list of erased elements.
fn function_is_erased_shape(mir: &Mir, function: &smelt_hir::FunctionType) -> bool {
    if function.is_async || matches!(mir.types.get(function.return_ty), Some(Type::Future(_))) {
        return false;
    }
    let Some(0) = function.rest else {
        return false;
    };
    let [param] = function.params.as_slice() else {
        return false;
    };
    matches!(
        mir.types.get(*param),
        Some(Type::List(item))
            if matches!(
                mir.types.get(*item),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Never)
            )
    )
}

/// Whether `target` names a local declared as the erased carrier.
fn operand_is_erased_local(mir: &Mir, locals: &[LocalDecl], target: &Operand) -> bool {
    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = target else {
        return false;
    };
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .is_some_and(|decl| {
            // A type parameter merges in place only where it renders erased
            // (`map::dict_assign_expr`); asking for the helper wherever one
            // could is harmless, since the item is emitted on demand.
            matches!(
                mir.types.get(decl.ty),
                Some(Type::Unknown | Type::TypeParam { .. })
            )
        })
}

/// Whether `operand` reads a local of a class type.
fn operand_is_class_local(mir: &Mir, locals: &[LocalDecl], operand: &Operand) -> bool {
    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand else {
        return false;
    };
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::Class { .. })))
}

/// Whether `dest` is a type parameter and `source` that parameter's optional.
fn reads_optional_at_type_param(
    mir: &Mir,
    locals: &[LocalDecl],
    dest: LocalId,
    source: LocalId,
) -> bool {
    let local_ty = |local: LocalId| {
        usize::try_from(local.0)
            .ok()
            .and_then(|index| locals.get(index))
            .map(|decl| decl.ty)
    };
    let (Some(dest_ty), Some(source_ty)) = (local_ty(dest), local_ty(source)) else {
        return false;
    };
    matches!(mir.types.get(dest_ty), Some(Type::TypeParam { .. }))
        && matches!(mir.types.get(source_ty), Some(Type::Optional(..)))
        && smelt_hir::type_normalize::peel_optional(&mir.types, source_ty).0 == dest_ty
}

/// Whether the local `base` is declared as a `Request` or `Response`.
fn local_holds_a_body(mir: &Mir, locals: &[LocalDecl], base: LocalId) -> bool {
    let Some(Type::Class { name, .. }) = usize::try_from(base.0)
        .ok()
        .and_then(|index| locals.get(index))
        .and_then(|local| mir.types.get(local.ty))
    else {
        return false;
    };
    matches!(
        stdlib_class_of_class_symbol(mir, *name),
        Some(StdlibClass::Request | StdlibClass::Response)
    )
}

/// The backend crates a demand links, for the generated manifest.
#[must_use]
pub(crate) fn backend_dependencies(demand: &RuntimeDemand) -> Vec<BackendDependency> {
    [
        (Need::DepReqwest, BackendDependency::Reqwest),
        (Need::DepSerdeJson, BackendDependency::SerdeJson),
        (Need::DepRegex, BackendDependency::Regex),
        (Need::DepRegress, BackendDependency::Regress),
        (Need::LocaleCompare, BackendDependency::IcuCollator),
        (Need::DepRand, BackendDependency::Rand),
        (Need::DepChrono, BackendDependency::Chrono),
        (Need::DepJiff, BackendDependency::Jiff),
        (Need::LocaleTag, BackendDependency::IcuLocale),
        (Need::LocaleCalendars, BackendDependency::IcuCalendar),
        (Need::DepUrl, BackendDependency::Url),
        (
            Need::DepUnicodeNormalization,
            BackendDependency::UnicodeNormalization,
        ),
        (Need::HttpServer, BackendDependency::Hyper),
        (Need::Sqlite, BackendDependency::Rusqlite),
        (Need::DepUuid, BackendDependency::Uuid),
        (Need::CryptoRandomValues, BackendDependency::GetRandom),
        (Need::DepSha, BackendDependency::Sha),
        (Need::DepHmac, BackendDependency::Hmac),
        (Need::Base64, BackendDependency::Base64),
        (Need::BigInt, BackendDependency::BigInt),
        (Need::PyInt, BackendDependency::BigInt),
        (Need::DepMd5, BackendDependency::Md5),
        (Need::DepIndexMap, BackendDependency::IndexMap),
        (Need::PyLruCache, BackendDependency::Lru),
        (Need::Columns, BackendDependency::SoaRs),
    ]
    .into_iter()
    .filter_map(|(need, dependency)| demand.has(need).then_some(dependency))
    // The number helper has no need of its own: every crate holds it.
    .chain([BackendDependency::RyuJs])
    .fold(Vec::new(), |mut dependencies, dependency| {
        // Two needs may link one crate (a JavaScript `bigint` and a Python
        // `int` both link `num-bigint`); the manifest names it once.
        if !dependencies.contains(&dependency) {
            dependencies.push(dependency);
        }
        dependencies
    })
}

/// Whether `place` reads a class method as a value: a field projection whose
/// name is a method of the receiver's class (or of an ancestor) and not one of
/// its stored fields. Codegen renders it as a closure over the receiver that
/// the erased call ABI invokes (`emitter::field_access`'s
/// `class_method_reference_expr`), whose arguments arrive as `SmeltUnknown`.
fn class_method_read_as_value(mir: &Mir, locals: &[LocalDecl], place: &Place) -> bool {
    let Place::Field { base, field } = place else {
        return false;
    };
    let Some(local) = usize::try_from(base.0).ok().and_then(|at| locals.get(at)) else {
        return false;
    };
    let Some(Type::Class { name, .. }) = mir.types.get(local.ty) else {
        return false;
    };
    let Some(receiver_class) = crate::classes::find_class(mir, *name) else {
        return false;
    };
    if crate::classes::effective_class_fields(mir, receiver_class)
        .iter()
        .any(|stored| stored.name == *field)
    {
        return false;
    }
    let mut current = Some(receiver_class);
    let mut seen = std::collections::HashSet::new();
    while let Some(ancestor) = current {
        if !seen.insert(ancestor.name) {
            break;
        }
        if ancestor.methods.iter().any(|method_id| {
            usize::try_from(method_id.0)
                .ok()
                .and_then(|at| mir.functions.get(at))
                .is_some_and(|function| {
                    matches!(
                        function.origin,
                        smelt_mir::HirOrigin::ClassMethod { method: declared, .. } if declared == *field
                    )
                })
        }) || ancestor
            .abstract_methods
            .iter()
            .any(|declared| declared.name == *field)
        {
            return true;
        }
        current = ancestor
            .base
            .and_then(|base_name| crate::classes::find_class(mir, base_name));
    }
    false
}

/// Whether a format directive reads `argument` as a primitive: a literal, a character
/// of a text, an element of a typed array, or a place of such a type, or a list of them
/// with `spread`. A place whose type is not known is read off an untyped value, which
/// can be an object.
fn is_scalar_argument(mir: &Mir, locals: &[LocalDecl], argument: &Operand, spread: bool) -> bool {
    let Some(place) = argument.place() else {
        return true;
    };
    if is_host_scalar(mir, locals, place) {
        return true;
    }
    place_ty_at_arguments(mir, locals, place).is_some_and(|ty| {
        let read = match mir.types.get(ty) {
            Some(Type::List(item)) if spread => *item,
            _ => ty,
        };
        crate::emitter::is_format_scalar(&mir.types, read)
    })
}

/// Whether `place` is a character of a text, an element of a typed array or a property
/// of a `RegExp`: primitives whose type no record of the program declares.
fn is_host_scalar(mir: &Mir, locals: &[LocalDecl], place: &Place) -> bool {
    if let Place::Index { base, .. } = place {
        return crate::place_types::local_ty(mir, locals, *base)
            .and_then(|ty| mir.types.get(ty))
            .is_some_and(|ty| ty.is_text() || is_typed_array(mir, ty));
    }
    let (Place::Field { field, .. }
    | Place::Global {
        projection: smelt_mir::GlobalProjection::Field(field),
        ..
    }) = place
    else {
        return false;
    };
    let owner = crate::place_types::owner_ty(mir, locals, place).and_then(|ty| mir.types.get(ty));
    matches!(owner, Some(Type::Class { name, .. })
        if stdlib_class_of_class_symbol(mir, *name)
            == Some(StdlibClass::RegExp))
        && mir
            .symbols
            .get(*field)
            .is_some_and(|name| smelt_stdlib::regexp_member(name).is_some())
}

/// Whether `ty` is a typed array, whose elements are numbers.
fn is_typed_array(mir: &Mir, ty: &Type) -> bool {
    matches!(ty, Type::Class { name, .. }
        if mir.symbols.get(*name).is_some_and(smelt_stdlib::is_typed_array_class_name))
}

/// The type of the slot `place` names, at the type arguments of the record it is in:
/// `first` of a `Slot<string, number>` is a `string`.
fn place_ty_at_arguments(
    mir: &Mir,
    locals: &[LocalDecl],
    place: &Place,
) -> Option<smelt_hir::TypeId> {
    let declared = crate::place_types::place_ty(mir, locals, place)?;
    let owner = crate::place_types::owner_ty(mir, locals, place).and_then(|ty| mir.types.get(ty));
    let Some(Type::Class { name, args }) = owner else {
        return Some(declared);
    };
    let params = crate::structural_views::record_type_params(mir, *name);
    let bound = crate::generic_bindings::CalleeTypeParamBindings::stated(
        params.into_iter().zip(args.iter().copied()),
    );
    crate::generic_bindings::substituted_type_id(mir, declared, &bound)
}

/// Whether `value`, assigned to `dest`, is a Python sort the emitter writes
/// with `smelt_py_sort`/`smelt_py_sort_by_key` (`emitter::list_ordering`): a
/// `sorted(..)` or a Python `list.sort(..)` (no JavaScript comparator, no list
/// result) that has a key or sorts items [`py_order_is_partial`]. An operand
/// of unknown type counts, since the item is only emitted on demand.
fn python_sort_follows_cpython(
    mir: &Mir,
    locals: &[LocalDecl],
    dest: LocalId,
    value: &Rvalue,
) -> bool {
    let item_is_partial = |list: &Operand| {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = list else {
            return true;
        };
        match local_type(locals, *local).and_then(|ty| mir.types.get(ty)) {
            Some(Type::List(item)) => py_order_is_partial(&mir.types, *item),
            _ => true,
        }
    };
    if let Rvalue::ListSorted { list, key, .. } = value {
        return key.is_some() || item_is_partial(list);
    }
    let Rvalue::ListSort {
        list,
        comparator: None,
        key,
        ..
    } = value
    else {
        return false;
    };
    let returns_list =
        local_type(locals, dest).is_some_and(|ty| matches!(mir.types.get(ty), Some(Type::List(_))));
    key.is_some() || (!returns_list && item_is_partial(list))
}

/// Whether Python's `<` orders values of type `ty` only partially: a `float`
/// (every comparison with a NaN is false), an `IntEnum`, whose members have no
/// Rust `Ord`, a union with one of them, or a tuple holding one.
pub(crate) fn py_order_is_partial(types: &smelt_hir::TypeInterner, ty: smelt_hir::TypeId) -> bool {
    if let Some(Type::Tuple(items)) = types.get(ty) {
        items.iter().any(|item| py_order_is_partial(types, *item))
    } else {
        matches!(
            types.get(ty),
            Some(Type::Float | Type::Class { .. } | Type::Union(_))
        )
    }
}

/// Whether a value of type `ty` is a list, or a tuple that holds one.
fn holds_list(types: &smelt_hir::TypeInterner, ty: smelt_hir::TypeId) -> bool {
    match types.get(ty) {
        Some(Type::List(_)) => true,
        Some(Type::Tuple(items)) => items.iter().any(|item| holds_list(types, *item)),
        _ => false,
    }
}

impl RuntimeDemand {
    /// A JavaScript sort asks its items for their text and for `undefined`: an
    /// item that is neither a string nor a scalar answers by its erased copy,
    /// one of a type parameter where its type argument may be absent.
    fn scan_js_order(&mut self, mir: &Mir, locals: &[LocalDecl], value: &Rvalue) {
        let is_param =
            |ty: smelt_hir::TypeId| matches!(mir.types.get(ty), Some(Type::TypeParam { .. }));
        if let Rvalue::ListSort { list, .. } = value
            && let Some(ty) = crate::place_types::operand_ty(mir, locals, list)
            && matches!(mir.types.get(ty), Some(Type::List(item)) if is_param(*item))
        {
            self.add(Need::NullishTest);
        }
        if !has_python(mir)
            && crate::js_order::ordered_by_text(mir, locals, value).is_some_and(|item| {
                !is_param(item)
                    && !matches!(
                        mir.types.get(item),
                        Some(
                            Type::String
                                | Type::Variants(_)
                                | Type::PyStr
                                | Type::Bool
                                | Type::Int
                                | Type::FixedInt(_)
                                | Type::Float
                        )
                    )
            })
        {
            self.add(Need::Unknown);
        }
    }

    /// Python's `<` of two values that are, or hold, a list orders the lists.
    fn scan_list_order(&mut self, mir: &Mir, locals: &[LocalDecl], rvalue: &Rvalue) {
        if let Rvalue::Binary {
            op:
                smelt_hir::BinOp::Lt
                | smelt_hir::BinOp::Lte
                | smelt_hir::BinOp::Gt
                | smelt_hir::BinOp::Gte,
            lhs: Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)),
            ..
        } = rvalue
            && local_type(locals, *local).is_some_and(|ty| holds_list(&mir.types, ty))
        {
            self.add(Need::ListOrder);
        }
    }

    /// A JavaScript `==`/`!=` demands the erased carrier unless both operands
    /// are typed primitives the emitter compares arm by arm
    /// ([`crate::loose_equality`]). An operand whose type this scan cannot
    /// read (a field or an indexed place) counts as erased: demanding the
    /// carrier for a comparison the emitter then types is harmless, the
    /// converse would not compile.
    fn scan_loose_equality(&mut self, mir: &Mir, locals: &[LocalDecl], rvalue: &Rvalue) {
        let Rvalue::Binary {
            op: smelt_hir::BinOp::JsLooseEq | smelt_hir::BinOp::JsLooseNotEq,
            lhs,
            rhs,
        } = rvalue
        else {
            return;
        };
        let local_ty = |operand: &Operand| match operand {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                local_type(locals, *local)
            }
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => None,
        };
        if let (Some(left), Some(right)) = (local_ty(lhs), local_ty(rhs))
            && (crate::loose_equality::is_optional_scalar_pair(mir, left, right)
                || crate::loose_equality::is_optional_object_pair(mir, left, right))
        {
            return;
        }
        let typed = |operand: &Operand| match operand {
            Operand::Const(constant) => crate::loose_equality::constant_kind(constant).is_some(),
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                local_type(locals, *local)
                    .is_some_and(|ty| crate::loose_equality::operand_kinds(mir, ty).is_some())
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        };
        if !(typed(lhs) && typed(rhs)) {
            self.add(Need::Unknown);
        }
    }

    /// A `typeof` of an optional whose present value's type does not fix the
    /// spelling is taken of the erased value; any other is written from the
    /// presence alone (`crate::classify::fixed_typeof`).
    fn scan_optional_typeof(&mut self, mir: &Mir, locals: &[LocalDecl], value: &Rvalue) {
        let Rvalue::TypeofValue { value: operand } = value else {
            return;
        };
        let ty = match operand.place() {
            Some(Place::Local(local)) => local_type(locals, *local),
            _ => crate::place_types::operand_ty(mir, locals, operand),
        };
        // Under several absences, the innermost value is the one asked.
        if let Some(declared) = ty
            && matches!(mir.types.get(declared), Some(Type::Optional(..)))
            && let (inner, _, _) = smelt_hir::type_normalize::peel_optional(&mir.types, declared)
            && crate::classify::fixed_typeof(mir, inner).is_none()
        {
            self.add(Need::Unknown);
        }
    }
}

/// The declared type of `local` in `locals`.
fn local_type(locals: &[LocalDecl], local: LocalId) -> Option<smelt_hir::TypeId> {
    usize::try_from(local.0)
        .ok()
        .and_then(|at| locals.get(at))
        .map(|decl| decl.ty)
}

/// Whether `operand`, read where a value of type `target` is expected, is a
/// host value (a stdlib class with an erasure adapter, `Uint8Array`, `Date`,
/// `Response`, ..) taken as a record or collection. Codegen converts it through
/// the host value's erasure adapter (`emitter::coercion`'s `rendered_at_type`),
/// which is written against the carrier.
fn host_value_coerces_to_collection(
    mir: &Mir,
    locals: &[LocalDecl],
    operand: &Operand,
    target: smelt_hir::TypeId,
) -> bool {
    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand else {
        return false;
    };
    let Some(source) = local_type(locals, *local) else {
        return false;
    };
    matches!(
        mir.types.get(target),
        Some(Type::Dict(_, _) | Type::List(_) | Type::Set(_))
    ) && matches!(mir.types.get(source), Some(Type::Class { name, .. })
        if stdlib_class_of_class_symbol(mir, *name).is_some_and(StdlibClass::erases_through_adapter))
}

/// Whether `terminator` hands a host value to a record or collection slot: a
/// `return` at such a return type, or an argument of a direct call at such a
/// parameter type (see [`host_value_coerces_to_collection`]).
fn host_flow_coerces_to_collection(
    mir: &Mir,
    locals: &[LocalDecl],
    terminator: &Terminator,
    return_ty: smelt_hir::TypeId,
) -> bool {
    if let Terminator::Return(operand) = terminator {
        return host_value_coerces_to_collection(mir, locals, operand, return_ty);
    }
    let Terminator::Call {
        callee: Callee::Static(callee, _),
        args,
        ..
    } = terminator
    else {
        return false;
    };
    let Some(function) = usize::try_from(callee.0)
        .ok()
        .and_then(|at| mir.functions.get(at))
    else {
        return false;
    };
    function.params.iter().zip(args).any(|(param, arg)| {
        local_type(&function.locals, *param)
            .is_some_and(|param_ty| host_value_coerces_to_collection(mir, locals, arg, param_ty))
    })
}

/// Whether a value of type `ty` can hold a function, which the console draws
/// by its name: one of a function type, or an erased one.
fn may_hold_a_function(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    crate::classes::type_holds(mir, ty, crate::classes::NominalStorage::Followed, &|held| {
        matches!(
            held,
            Type::Function(_) | Type::Unknown | Type::TypeParam { .. }
        )
    })
}

/// Whether `terminator` is a `console.log` of a value whose storage holds a
/// function. One with properties of its own is drawn as the erased object it
/// is (`impl SmeltInspect for Rc<F>`).
fn logs_a_value_holding_a_function(
    mir: &Mir,
    locals: &[LocalDecl],
    terminator: &Terminator,
) -> bool {
    logs_a_value_where(locals, terminator, |ty| {
        crate::classes::type_holds_function(mir, ty, crate::classes::NominalStorage::Followed)
    })
}

/// Whether `terminator` is a `console.log` of a regex match, which is printed
/// through its erasure (`impl SmeltInspect for SmeltMatch`).
fn logs_a_match(mir: &Mir, locals: &[LocalDecl], terminator: &Terminator) -> bool {
    let is_match = |name: smelt_hir::Symbol| {
        matches!(
            mir.symbols
                .get(name)
                .and_then(smelt_stdlib::typescript_stdlib_class),
            Some(StdlibClass::Match | StdlibClass::MatchGroups)
        )
    };
    logs_a_value_where(locals, terminator, |ty| {
        crate::classes::type_holds_class(mir, ty, is_match)
    })
}

/// Whether `terminator` is a `console.log` of a local whose type `is_wanted`.
fn logs_a_value_where(
    locals: &[LocalDecl],
    terminator: &Terminator,
    is_wanted: impl Fn(smelt_hir::TypeId) -> bool,
) -> bool {
    let Terminator::Call {
        callee: Callee::Builtin(smelt_mir::BuiltinFn::ConsoleLog { .. }),
        args,
        ..
    } = terminator
    else {
        return false;
    };
    args.iter().any(|arg| {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = arg else {
            return false;
        };
        local_type(locals, *local).is_some_and(&is_wanted)
    })
}

/// Whether `place` is a property of a declared object at a text key that no set of texts
/// bounds.
fn class_with_a_text_key(mir: &Mir, locals: &[LocalDecl], place: &Place) -> bool {
    let Place::Index { base, index, .. } = place else {
        return false;
    };
    let held = |local: LocalId| local_type(locals, local).and_then(|ty| mir.types.get(ty));
    let key = index.local().and_then(held);
    matches!(held(*base), Some(Type::Class { .. } | Type::Union(_)))
        && matches!(
            key,
            Some(Type::String | Type::PropKey | Type::TypeParam { .. })
        )
}

/// Whether `place` reads a class value with a run-time string key
/// (`raw[key]`). The key can name any declared member, so codegen looks it up
/// on the value's erased view (`emitter::place`'s keyed class read); without
/// the carrier it could only answer `undefined`.
fn class_read_with_a_runtime_key(mir: &Mir, locals: &[LocalDecl], place: &Place) -> bool {
    let Place::Index { base, index, .. } = place else {
        return false;
    };
    let base_is_class = local_type(locals, *base)
        .is_some_and(|ty| matches!(mir.types.get(ty), Some(Type::Class { .. })));
    let key_is_text = match index.as_ref() {
        Operand::Const(Constant::String(_) | Constant::StringUnits(_)) => true,
        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
            let key = local_type(locals, *local).and_then(|ty| mir.types.get(ty));
            key.is_some_and(|own| own.is_text() || matches!(own, Type::Variants(_)))
        }
        Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => false,
    };
    base_is_class && key_is_text
}

/// Whether a pattern of type `ty` can be an erased value, whose `RegExp` only
/// the runtime recognizes. A text, a `RegExp` and a union with arms of its own
/// never are.
fn pattern_may_be_erased(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    match mir.types.get(crate::classify::strip_optionals(mir, ty)) {
        Some(Type::Unknown | Type::TypeParam { .. }) => true,
        Some(Type::Union(_)) => !crate::union_storage::union_is_concrete(
            mir,
            crate::classify::strip_optionals(mir, ty),
            &|_| false,
        ),
        Some(Type::Class { name, .. }) => mir.symbols.get(*name) != Some("RegExp"),
        _ => false,
    }
}

/// Whether `base` is a bigint typed-array view (`BigInt64Array`,
/// `BigUint64Array`), whose indexed elements are `BigInt` values read and
/// written through the bigint runtime (`SmeltTypedArray::get_bigint`).
fn indexes_a_bigint_view(mir: &Mir, locals: &[LocalDecl], base: LocalId) -> bool {
    local_type(locals, base).is_some_and(|ty| {
        matches!(mir.types.get(ty), Some(Type::Class { name, .. })
            if mir.symbols.get(*name).is_some_and(|text| matches!(text, "BigInt64Array" | "BigUint64Array")))
    })
}

/// Whether some `Set` of the program holds members of a type parameter
/// (`Set<T>`, `Set<T | undefined>`).
///
/// Its Rust type is written once, for every `T`, so it is a `SmeltJsSet`. The
/// same set is a `Set<string>` where `T` is `string`, and must have the same
/// Rust type there: the two names are one object.
fn a_set_is_generic_over_its_members(mir: &Mir, reachable: &ReachableTypes) -> bool {
    fn names_a_param(mir: &Mir, member: smelt_hir::TypeId) -> bool {
        match mir.types.get(member) {
            Some(Type::TypeParam { .. }) => true,
            Some(Type::Optional(inner, _)) => names_a_param(mir, *inner),
            Some(Type::Union(arms)) => arms.iter().any(|arm| names_a_param(mir, *arm)),
            _ => false,
        }
    }
    reachable.ids().any(
        |id| matches!(mir.types.get(id), Some(Type::Set(member)) if names_a_param(mir, *member)),
    )
}

/// Whether some `Set` of the program can have both `null` and `undefined` as
/// members: its member type admits both, or is a type parameter in a program
/// with such a type to instantiate it at.
fn a_set_holds_both_absences(mir: &Mir, reachable: &ReachableTypes) -> bool {
    let admits_both = |ty: smelt_hir::TypeId| {
        matches!(mir.types.get(ty), Some(Type::Optional(inner, _))
            if matches!(mir.types.get(*inner), Some(Type::Optional(..))))
    };
    let mut generic_set = false;
    let mut both = false;
    for id in reachable.ids() {
        both |= admits_both(id);
        if let Some(Type::Set(member)) = mir.types.get(id) {
            if admits_both(*member) {
                return true;
            }
            generic_set |= matches!(mir.types.get(*member), Some(Type::TypeParam { .. }));
        }
    }
    generic_set && both
}

/// Whether `ty` is a list, a `Set`, a `Map` or a dictionary.
const fn is_container(ty: &Type) -> bool {
    matches!(
        ty,
        Type::List(_) | Type::Set(_) | Type::JsMap(..) | Type::Dict(..)
    )
}

/// Whether `ty` is a container that holds another one, in a tuple or an
/// optional too.
fn holds_nested_container(mir: &Mir, ty: &Type) -> bool {
    is_container(ty) && ty.children().any(|held| reaches(mir, held, is_container))
}

/// Whether `ty`, or what it holds in a tuple or an optional, is `wanted`.
fn reaches(mir: &Mir, ty: smelt_hir::TypeId, wanted: impl Fn(&Type) -> bool) -> bool {
    let mut held = vec![ty];
    while let Some(next) = held.pop().and_then(|id| mir.types.get(id)) {
        if wanted(next) {
            return true;
        }
        if matches!(next, Type::Tuple(_) | Type::Optional(..)) {
            held.extend(next.children());
        }
    }
    false
}

/// Whether what a container holds at the type `element` can be a container.
pub(crate) fn can_be_a_container(mir: &Mir, element: smelt_hir::TypeId) -> bool {
    reaches(mir, element, |ty| {
        is_container(ty) || matches!(ty, Type::TypeParam { .. })
    })
}

/// Whether a value of type `ty` can hold a container: `ty` is a type parameter,
/// or a container, a tuple or an optional of something that can be one.
pub(crate) fn can_hold_a_container(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    mir.types.get(ty).is_some_and(|value| {
        let holds = is_container(value) || matches!(value, Type::Tuple(_) | Type::Optional(..));
        matches!(value, Type::TypeParam { .. })
            || holds && value.children().any(|held| can_be_a_container(mir, held))
    })
}
