//! What each operation does with the values a container holds.
//!
//! A type parameter stays a Rust generic while nothing asks a value of it what
//! it is ([`crate::type_param_uses`]). Whether an operation asks is a fact of
//! the operation, and [`ItemUse::of`] states it once for each: it only moves
//! what it is given, the type argument answers what it asks, or it reads the
//! value.
//!
//! With the answer goes the container the operation works on and what it puts
//! in there. A container of the parameter put into one of erased values would
//! be copied, so an operation that moves says where to
//! ([`crate::emitter`]'s `type_param_seams` looks at each).
//!
//! The match has no `_` arm: an operation added later does not compile until
//! it is given an answer. [`Answer::Reads`] is the one that is always safe.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the uses table and the emitter"
)]

use smelt_hir::{AsyncOp, PyCollectionMethod};
use smelt_mir::{MirListSpliceItem, Operand, Rvalue};

/// What an operation asks of the values it is given.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Answer<'mir> {
    /// Nothing, and what it gives is made by it or by a function it calls: an
    /// empty list, a closure, a call.
    Makes,
    /// Nothing: it stores, moves, removes or counts them.
    Moves,
    /// Only of the key, which the container finds by the equality of its own
    /// key type. `None` where every value it is given is of that type.
    Keyed(Option<&'mir Operand>),
    /// Whether two are equal. Python's type argument answers.
    Compares,
    /// Their text. Python's type argument answers.
    Shows,
    /// Their order, by what a function gives for each where there is one.
    Orders(Option<&'mir Operand>),
    /// Nothing of its own: the result is one of them, and the slot it goes to
    /// says whether it is still what it was.
    Passes,
    /// What each is, for an answer that is a number, a text or a truth of its
    /// own. JavaScript answers from an erased copy of each
    /// ([`crate::generic_inspection`]).
    Asks,
    /// What a value holds.
    Reads,
}

/// What an operation does with the values it is given.
#[derive(Clone, Debug)]
pub(crate) struct ItemUse<'mir> {
    /// What it asks of them.
    pub(crate) answer: Answer<'mir>,
    /// The container or the function it works on.
    pub(crate) on: Option<&'mir Operand>,
    /// The values it puts into that container.
    pub(crate) stores: Vec<&'mir Operand>,
    /// The containers whose items it puts into that container.
    pub(crate) merges: Vec<&'mir Operand>,
}

impl<'mir> ItemUse<'mir> {
    /// An operation with `answer` that works on no container.
    const fn new(answer: Answer<'mir>) -> Self {
        Self {
            answer,
            on: None,
            stores: Vec::new(),
            merges: Vec::new(),
        }
    }

    /// The same, working on `container`.
    fn on(self, container: &'mir Operand) -> Self {
        Self {
            on: Some(container),
            ..self
        }
    }

    /// The same, putting `values` into the container.
    fn stores(self, values: impl IntoIterator<Item = &'mir Operand>) -> Self {
        Self {
            stores: values.into_iter().collect(),
            ..self
        }
    }

    /// The same, putting the items of `containers` into the container.
    fn merges(self, containers: impl IntoIterator<Item = &'mir Operand>) -> Self {
        Self {
            merges: containers.into_iter().collect(),
            ..self
        }
    }

    /// The same, putting `items` into the container, one spread by its own.
    fn splices(self, items: &'mir [MirListSpliceItem]) -> Self {
        let of = |spread: bool| {
            items
                .iter()
                .filter(move |item| item.spread == spread)
                .map(|item| &item.value)
        };
        self.stores(of(false)).merges(of(true))
    }

    /// Whether the operation asks nothing of the values it is given.
    pub(crate) const fn moves(&self) -> bool {
        matches!(self.answer, Answer::Makes | Answer::Moves)
    }

    /// What `value` does.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each answer; every operation is named in one"
    )]
    pub(crate) fn of(value: &'mir Rvalue) -> Self {
        let makes = || Self::new(Answer::Makes);
        let moves = |on| Self::new(Answer::Moves).on(on);
        let keyed = |on, key| Self::new(Answer::Keyed(key)).on(on);
        match value {
            // A literal is judged by the slot of each part, where one is a value
            // of another type; an empty one holds nothing yet. A set and a
            // record hash what they are made with.
            Rvalue::List(_) | Rvalue::Tuple(_) => makes(),
            Rvalue::Set(items) if items.is_empty() => makes(),
            Rvalue::Dict(entries) if entries.is_empty() => makes(),
            // An allocation holds no value yet, only the default of its type.
            Rvalue::ListFromLength { .. }
            | Rvalue::ListWithCapacity { .. }
            // Capturing moves into the closure.
            | Rvalue::Closure { .. }
            // A `yield` hands its value out whole; it gives what the caller
            // sends back, of the type the generator declares.
            | Rvalue::GeneratorYield { .. }
            | Rvalue::GeneratorYielded { .. }
            | Rvalue::GeneratorCompleted { .. }
            | Rvalue::GeneratorFromProtocol { .. } => makes(),

            // A function is noted, or called, as it is. The other steps bind values
            // of no static type.
            Rvalue::PyCallBinding { step, args } => match (step, args.first()) {
                (smelt_hir::PyCallStep::Describe { .. } | smelt_hir::PyCallStep::Held, Some(function)) => moves(function),
                _ => Self::new(Answer::Reads),
            },

            // What a called function does with a value is judged in its body,
            // and whether its signature takes one as it is by the signature.
            Rvalue::ClosureCall { callee, .. }
            | Rvalue::ClosureCallSpread { callee, .. }
            | Rvalue::ClosureCallRest { callee, .. }
            | Rvalue::ErasedFunctionMethodCall {
                receiver: callee, ..
            } => makes().on(callee),
            Rvalue::ListCallback { list, .. } | Rvalue::ListReduce { list, .. } => {
                makes().on(list)
            }
            Rvalue::ListFromLengthMap { .. } => makes(),
            Rvalue::AsyncOp { op, .. } => Self::of_async(*op),

            // The container itself: its size, its name, its position, its state.
            Rvalue::Len { operand }
            | Rvalue::IsEmpty { operand, .. }
            | Rvalue::FunctionName { operand } => moves(operand),
            Rvalue::WalkGoesOn { position } => moves(position),
            Rvalue::RemovalCount { object } => moves(object),
            // Whether a variable is assigned yet.
            Rvalue::BindingCheck { .. } => Self::new(Answer::Moves),
            Rvalue::CollectionNext { collection, .. }
            | Rvalue::CheckedCollectionNext { collection, .. }
            | Rvalue::CollectionAt { collection, .. }
            | Rvalue::CollectionIterator { collection, .. }
            | Rvalue::WeakCollection { collection } => moves(collection),
            Rvalue::ObjectIntegritySet { object, .. }
            | Rvalue::ObjectIntegrityTest { object, .. }
            | Rvalue::ObjectIntegrityGuard { object, .. } => moves(object),
            Rvalue::BindThis { callee, .. } | Rvalue::BindOwnThis { callee } => moves(callee),

            // A generator, and the step it gives.
            Rvalue::GeneratorNext { generator, .. }
            | Rvalue::GeneratorCollect { generator, .. }
            | Rvalue::GeneratorTake { generator, .. }
            | Rvalue::GeneratorStarted { generator } => moves(generator),
            Rvalue::GeneratorDone { result } | Rvalue::GeneratorValue { result } => moves(result),

            // Lists.
            Rvalue::DictEntryPush { entry, item, .. } => moves(entry).stores([item]),
            Rvalue::ListPush { list, item } | Rvalue::ListInsert { list, item, .. } => {
                moves(list).stores([item])
            }
            Rvalue::ListFill { list, value: item, .. } => moves(list).stores([item]),
            Rvalue::ListExtend { list, other } => moves(list).merges([other]),
            Rvalue::PythonSliceAssign { list, items, .. } => moves(list).merges([items]),
            Rvalue::ListUnshift { list, items } | Rvalue::ListSplice { list, items, .. } => {
                moves(list).splices(items)
            }
            Rvalue::ListReverse { list }
            | Rvalue::ListCopyWithin { list, .. }
            | Rvalue::PythonSliceDelete { list, .. }
            | Rvalue::ListClear { list }
            | Rvalue::ListPop { list, .. }
            | Rvalue::PyListPopAt { list, .. }
            | Rvalue::PyListDeleteAt { list, .. }
            | Rvalue::PyListStoreAt { list, .. }
            | Rvalue::ListShift { list }
            | Rvalue::ListResize { list, .. }
            | Rvalue::ListVacate { list, .. }
            // A new list of the same items.
            | Rvalue::ListSlice { list, .. }
            | Rvalue::ListWith { list, .. }
            | Rvalue::ListRepeat { list, .. }
            | Rvalue::ListProjection { list, .. }
            | Rvalue::ListCopy { list }
            | Rvalue::ListReversed { list }
            | Rvalue::ListEnumerate { list }
            | Rvalue::ListIterator { list, .. }
            | Rvalue::ListToTuple { list }
            | Rvalue::ListConcat { left: list, .. }
            | Rvalue::ListZip { left: list, .. }
            // One of its items.
            | Rvalue::ListRandomChoice { list }
            | Rvalue::PythonListRead { list, .. }
            | Rvalue::PythonUnpack { items: list, .. }
            | Rvalue::PythonSequenceRead { sequence: list, .. }
            | Rvalue::PythonStepSlice { sequence: list, .. } => moves(list),
            // Whether an erased view left it with a value of another type.
            Rvalue::ListCheck { list } => moves(list),
            Rvalue::PropertyReadCheck { .. } => Self::new(Answer::Moves),
            Rvalue::PropertyKept { object, .. } => moves(object),
            Rvalue::TupleIndex { tuple, .. }
            | Rvalue::TupleSlice { tuple, .. }
            | Rvalue::TupleToList { tuple } => moves(tuple),

            // Maps, records and sets, and Python's containers.
            Rvalue::DictClear { dict }
            | Rvalue::DictPopItem { dict }
            | Rvalue::DictCopy { dict }
            | Rvalue::DictProjection { dict, .. } => moves(dict),
            Rvalue::EnumeratedKeyKept { object: dict, key, .. }
            | Rvalue::DictContainsKey { dict, key, .. }
            | Rvalue::DictRemoveKey { dict, key }
            | Rvalue::DictGet { dict, key, .. }
            | Rvalue::DictPop { dict, key, .. }
            | Rvalue::PythonDictRead { dict, key } => keyed(dict, Some(key)),
            Rvalue::DictSet { dict, key, value: held }
            | Rvalue::DictSetDefault { dict, key, default: held } => {
                keyed(dict, Some(key)).stores([held])
            }
            Rvalue::DictUpdate { dict, other } => keyed(dict, None).merges([other]),
            // The runtime writes into the target whatever it is, and gives it
            // back.
            Rvalue::DictAssign { target, sources, .. } => {
                Self::new(Answer::Passes).on(target).merges(sources)
            }
            Rvalue::SetClear { set } | Rvalue::SetCopy { set } | Rvalue::SetProjection { set, .. } => {
                moves(set)
            }
            Rvalue::SetContains { set, .. } | Rvalue::SetRemove { set, .. } => keyed(set, None),
            Rvalue::SetAdd { set, item } => keyed(set, None).stores([item]),
            Rvalue::SetUpdate { set, other, .. } => keyed(set, None).merges([other]),
            Rvalue::SetBinary { left, .. }
            | Rvalue::SetRelation { left, .. }
            | Rvalue::SetDisjoint { left, .. } => keyed(left, None),
            Rvalue::ListToSet { list } | Rvalue::ListPairsToDict { list } => keyed(list, None),
            Rvalue::TupleToSet { tuple } => keyed(tuple, None),
            Rvalue::PyCollectionNew { .. } => Self::new(Answer::Keyed(None)),
            Rvalue::PyCollectionOp {
                method,
                receiver,
                args,
            } => Self::of_py_collection(*method, args).on(receiver),

            Rvalue::Binary { op, .. } if op.is_equality() => Self::new(Answer::Compares),
            Rvalue::ListContains { list, .. }
            | Rvalue::ListCount { list, .. }
            | Rvalue::ListIndex { list, .. }
            | Rvalue::ListRemove { list, .. }
            | Rvalue::ListSearch { list, .. }
            | Rvalue::TupleContains { tuple: list, .. } => Self::new(Answer::Compares).on(list),
            Rvalue::PyStr { .. }
            | Rvalue::PyRepr { .. }
            | Rvalue::PyExceptionNew { .. }
            | Rvalue::PyExceptionArgsNew { .. } => Self::new(Answer::Shows),
            Rvalue::ListSort {
                list,
                comparator,
                key,
                ..
            } => Self::new(Answer::Orders(comparator.as_ref().or(key.as_ref()))).on(list),
            Rvalue::ListSorted { list, key, .. }
            | Rvalue::PythonListExtrema { list, key, .. }
            | Rvalue::PySorted { list, key, .. }
            | Rvalue::PyListSort { list, key, .. }
            | Rvalue::PyExtremum { list, key, .. } => {
                Self::new(Answer::Orders(key.as_ref())).on(list)
            }

            // One of the operands, or an object made of them.
            Rvalue::Use(_)
            | Rvalue::StoreBack(_)
            | Rvalue::Set(_)
            | Rvalue::Dict(_)
            | Rvalue::Struct { .. }
            | Rvalue::RecordSpread { .. }
            | Rvalue::GlobalGet { .. }
            | Rvalue::GlobalSet { .. }
            | Rvalue::Await(_)
            | Rvalue::UnknownCast { .. }
            | Rvalue::ClaimedRead { .. }
            | Rvalue::PropertyReadAt { .. }
            | Rvalue::BoxPrimitive { .. }
            | Rvalue::PresentValue { .. }
            | Rvalue::OptionalCoalesce { .. }
            | Rvalue::OptionalDefault { .. }
            | Rvalue::OptionalField { .. }
            | Rvalue::OptionalIndex { .. }
            // A method or a constructor, whose own signature takes the values.
            | Rvalue::UnionMethod { .. }
            | Rvalue::BoundMethod { .. }
            | Rvalue::BoundField { .. }
            | Rvalue::BoundValue { .. }
            | Rvalue::OptionalMethod { .. }
            | Rvalue::StaticDispatch { .. }
            | Rvalue::ExternalClassInstance { .. }
            | Rvalue::Construct { .. }
            | Rvalue::ConstructSpread { .. }
            | Rvalue::ConstructLike { .. }
            | Rvalue::HostConstruct { .. }
            | Rvalue::ClassValue { .. }
            | Rvalue::CallableObjectAssign { .. }
            | Rvalue::AccessorFunction { .. }
            | Rvalue::ArgumentsObject { .. }
            // The same function, under another name.
            | Rvalue::FunctionNamedAs { .. } => Self::new(Answer::Passes),

            Rvalue::Unary { .. }
            | Rvalue::Binary { .. }
            | Rvalue::NumericPredicate { .. }
            | Rvalue::PrimitiveCast { .. }
            | Rvalue::ObjectToStringTag { .. }
            | Rvalue::InstanceOf { .. }
            | Rvalue::InstanceOfValue { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::UnionArmTest { .. }
            | Rvalue::TypeofValue { .. }
            | Rvalue::PrototypeSentinel { .. }
            // An operator of Python's, or a value at the type it was found to be.
            | Rvalue::PyValueCall { .. }
            | Rvalue::PyValueMeasured { .. }
            | Rvalue::PyValueMethod { .. }
            | Rvalue::PyValueContains { .. }
            | Rvalue::PyValueIterate { .. }
            | Rvalue::PyValueUnpack { .. }
            | Rvalue::PyValueRead { .. } => Self::new(Answer::Asks),

            // Text, numbers, dates, the host: the value itself.
            Rvalue::ThisRead
            | Rvalue::MethodPlaceholder
            // The write that follows it is judged where it is made.
            | Rvalue::AccessorSet { .. }
            | Rvalue::KeyedAccessorSet { .. }
            | Rvalue::RequirePromiseReceiver { .. }
            | Rvalue::NumericAbs { .. }
            | Rvalue::NumericRound { .. }
            | Rvalue::NumericExtrema { .. }
            | Rvalue::NumericHypot { .. }
            | Rvalue::NumericUnaryFunc { .. }
            | Rvalue::NumericPow { .. }
            | Rvalue::NumericAtan2 { .. }
            | Rvalue::NumericRandom
            | Rvalue::NumericRandomInt { .. }
            | Rvalue::NumericToStringRadix { .. }
            | Rvalue::NumericFormat { .. }
            | Rvalue::ParseIntRadix { .. }
            | Rvalue::StringCase { .. }
            | Rvalue::StringIsWellFormed { .. }
            | Rvalue::StringToWellFormed { .. }
            | Rvalue::StringNormalize { .. }
            | Rvalue::StringNormalizeTo { .. }
            | Rvalue::SymbolUnique { .. }
            | Rvalue::SymbolDescription { .. }
            | Rvalue::SymbolFor { .. }
            | Rvalue::SymbolDescribed { .. }
            | Rvalue::SymbolKeyFor { .. }
            | Rvalue::StructuredClone { .. }
            | Rvalue::NumberToLocaleString { .. }
            | Rvalue::StringTrim { .. }
            | Rvalue::StringLocaleCompare { .. }
            | Rvalue::StringAffix { .. }
            | Rvalue::StringSearch { .. }
            | Rvalue::StringReplace { .. }
            | Rvalue::StringRemoveAffix { .. }
            | Rvalue::StringRepeat { .. }
            | Rvalue::StringFromCodes { .. }
            | Rvalue::TextConcat { .. }
            | Rvalue::StringPad { .. }
            | Rvalue::StringPredicate { .. }
            | Rvalue::ErasedPatternCall { .. }
            | Rvalue::GlobalPattern { .. }
            | Rvalue::RegexIsMatch { .. }
            | Rvalue::RegexReplace { .. }
            | Rvalue::RegexReplaceCallback { .. }
            | Rvalue::RegexSplit { .. }
            | Rvalue::RegexFind { .. }
            | Rvalue::RegexExec { .. }
            | Rvalue::RegexTest { .. }
            | Rvalue::RegexMatchAll { .. }
            | Rvalue::StringCharAt { .. }
            | Rvalue::StringCharCodeAt { .. }
            | Rvalue::StringCodePointAt { .. }
            | Rvalue::StringContains { .. }
            | Rvalue::StringSlice { .. }
            | Rvalue::HeadersNew { .. }
            | Rvalue::UrlSearchParamsNew { .. }
            | Rvalue::TextEncoderNew
            | Rvalue::TextDecoderNew { .. }
            | Rvalue::TextEncoderOp { .. }
            | Rvalue::TextDecoderOp { .. }
            | Rvalue::DateFormatNew { .. }
            | Rvalue::DateFormatOp { .. }
            | Rvalue::DateFormatLocales { .. }
            | Rvalue::GlobalObject
            | Rvalue::TypedArrayNew { .. }
            | Rvalue::ByteArrayOp { .. }
            | Rvalue::UrlSearchParamsOp { .. }
            | Rvalue::AbortOp { .. }
            | Rvalue::CryptoOp { .. }
            | Rvalue::FormDataNew
            | Rvalue::ErrorNew { .. }
            | Rvalue::FormDataOp { .. }
            | Rvalue::ResponseNew { .. }
            | Rvalue::EventEmitterNew
            | Rvalue::ProcessEnv
            | Rvalue::ProcessEnvRead { .. }
            | Rvalue::ProcessArgv
            | Rvalue::ConsoleValue
            | Rvalue::ProcessStream { .. }
            | Rvalue::StreamWrite { .. }
            | Rvalue::EventEmitterOp { .. }
            | Rvalue::HttpCreateServer { .. }
            | Rvalue::SqliteOpen { .. }
            | Rvalue::SqliteOp { .. }
            | Rvalue::HttpCreateFetchServer { .. }
            | Rvalue::HttpServerOp { .. }
            | Rvalue::IncomingMessageOp { .. }
            | Rvalue::ServerResponseOp { .. }
            | Rvalue::RequestNew { .. }
            | Rvalue::RequestOp { .. }
            | Rvalue::ResponseOp { .. }
            | Rvalue::HeadersOp { .. }
            | Rvalue::ConcatSpread { .. }
            | Rvalue::ArrayLength { .. }
            | Rvalue::ListFlat { .. }
            | Rvalue::ListSum { .. }
            | Rvalue::ListBoolFold { .. }
            | Rvalue::ListRange { .. }
            | Rvalue::PyMemoContains { .. }
            | Rvalue::PyMemoGet { .. }
            | Rvalue::PyMemoStore { .. }
            | Rvalue::StringSplit { .. }
            | Rvalue::StringChars { .. }
            | Rvalue::PyStrByteLen { .. }
            | Rvalue::PyStrCharAt { .. }
            | Rvalue::PyStrSlice { .. }
            | Rvalue::StringJoin { .. }
            | Rvalue::JsonStringify { .. }
            | Rvalue::JsonIndent { .. }
            | Rvalue::ConsoleText { .. }
            | Rvalue::HttpGetText { .. }
            | Rvalue::DateNow
            | Rvalue::DateSetNow { .. }
            | Rvalue::DateResetNow
            | Rvalue::DateTimezoneOffset { .. }
            | Rvalue::DateSetTimezoneOffset { .. }
            | Rvalue::DateResetTimezoneOffset
            | Rvalue::VitestMockFn { .. }
            | Rvalue::VitestMockCalledTimes { .. }
            | Rvalue::VitestMockCalledWith { .. }
            | Rvalue::TestRuntimeCheck { .. }
            | Rvalue::FastCheckNamespace
            | Rvalue::FastCheckRun { .. }
            | Rvalue::VitestRestoreAllMocks
            | Rvalue::VitestSpyOn { .. }
            | Rvalue::VitestAsymmetricEqual { .. }
            | Rvalue::VitestMockLastResolvedWith { .. }
            | Rvalue::DateTimezoneContext { .. }
            | Rvalue::DateToIsoString { .. }
            | Rvalue::DateToString { .. }
            | Rvalue::DateToUtcString { .. }
            | Rvalue::DateFromParts { .. }
            | Rvalue::DateFromValue { .. }
            | Rvalue::DateGetPart { .. }
            | Rvalue::DateSetTime { .. }
            | Rvalue::DateSetPart { .. }
            | Rvalue::UrlField { .. }
            | Rvalue::BlobFromParts { .. }
            | Rvalue::BlobOp { .. }
            | Rvalue::BuiltinNamespace { .. }
            | Rvalue::UnmodeledImport
            | Rvalue::HostGlobalRead { .. }
            | Rvalue::HostGlobalWrite { .. }
            | Rvalue::HostGlobalPresent { .. }
            | Rvalue::FunctionTableLookup { .. }
            | Rvalue::ObjectFromPrototype { .. }
            | Rvalue::DefineProperties { .. }
            | Rvalue::PropertyDescriptor { .. }
            | Rvalue::ReflectDefine { .. }
            | Rvalue::ReflectGet { .. }
            | Rvalue::ReflectSet { .. }
            | Rvalue::SetPrototypeOf { .. }
            | Rvalue::ErasedIterableTake { .. }
            | Rvalue::ErasedArrayLike { .. }
            | Rvalue::ErasedIterate { .. }
            | Rvalue::UriTranscode { .. }
            | Rvalue::HostModuleCall { .. }
            | Rvalue::UrlOp { .. }
            | Rvalue::PythonDivision { .. }
            | Rvalue::PropertyWriteCheck { .. }
            | Rvalue::MethodCheck { .. }
            | Rvalue::PyValueTypeName { .. }
            | Rvalue::PyValueInstance { .. }
            | Rvalue::PyJsonDumps { .. }
            | Rvalue::PyJsonLoads { .. }
            | Rvalue::PyExceptionArgs { .. }
            | Rvalue::PyExceptionTypeName { .. }
            | Rvalue::PyWrite { .. }
            | Rvalue::PyExceptionValue { .. }
            | Rvalue::PyExceptionClassOf { .. }
            | Rvalue::PyExceptionClassNew { .. }
            | Rvalue::PyExceptionClassBelow { .. }
            | Rvalue::PyExceptionClassName { .. }
            | Rvalue::PyExceptionTraceback { .. }
            | Rvalue::PyExceptionContext { .. }
            | Rvalue::PyExceptionHandling { .. }
            | Rvalue::PyExceptionCaughtBy { .. }
            | Rvalue::PyExceptionFromInstance { .. }
            | Rvalue::PyExceptionInstance { .. }
            | Rvalue::PyExceptionDefaultText { .. }
            | Rvalue::Base64Transcode { .. }
            | Rvalue::RegExpCompile { .. }
            | Rvalue::DataViewAccess { .. }
            | Rvalue::BigIntCall { .. }
            | Rvalue::PyStrCall { .. }
            | Rvalue::PyNumericCall { .. }
            | Rvalue::UrlNew { .. }
            | Rvalue::JsonParse { .. }
            | Rvalue::PyFormat { .. }
            | Rvalue::PyFormatDynamic { .. }
            | Rvalue::PyLibraryCall { .. }
            | Rvalue::PyBytesLiteral { .. }
            | Rvalue::GlobalTextPush { .. } => Self::new(Answer::Reads),
        }
    }

    /// What an operation on promises does. A promise is a handle: it is
    /// awaited, raced, chained or spawned whole, and what one gives is judged
    /// where it arrives.
    const fn of_async(op: AsyncOp) -> Self {
        Self::new(match op {
            AsyncOp::All
            | AsyncOp::Race
            | AsyncOp::Any
            | AsyncOp::AllSettled
            | AsyncOp::Reject
            | AsyncOp::Resolve
            | AsyncOp::Promise
            | AsyncOp::Then
            | AsyncOp::Catch
            | AsyncOp::Finally
            | AsyncOp::ImportModule(_)
            | AsyncOp::PyGather
            | AsyncOp::PyGatherSettled
            | AsyncOp::PyRun
            | AsyncOp::WaitFor => Answer::Moves,
            // Hands over a function or a task, and gives a handle of its own.
            AsyncOp::SpawnLocal
            | AsyncOp::CreateTask
            | AsyncOp::SetTimeout
            | AsyncOp::SetInterval => Answer::Makes,
            AsyncOp::Sleep
            | AsyncOp::PySleep
            | AsyncOp::ExitDrain
            | AsyncOp::EvaluateModule(_)
            | AsyncOp::ClearTimeout
            | AsyncOp::ClearInterval
            | AsyncOp::HttpGetText
            | AsyncOp::HttpFetch => Answer::Reads,
        })
    }

    /// What a method of one of Python's `collections` containers does with
    /// `args`.
    fn of_py_collection(method: PyCollectionMethod, args: &'mir [Operand]) -> Self {
        let keyed = || Self::new(Answer::Keyed(None));
        match method {
            PyCollectionMethod::Append | PyCollectionMethod::AppendLeft => {
                Self::new(Answer::Moves).stores(args)
            }
            PyCollectionMethod::Extend | PyCollectionMethod::ExtendLeft => {
                Self::new(Answer::Moves).merges(args)
            }
            PyCollectionMethod::SetIndex => Self::new(Answer::Moves).stores(args.get(1)),
            PyCollectionMethod::DequePop
            | PyCollectionMethod::PopLeft
            | PyCollectionMethod::Rotate
            | PyCollectionMethod::Clear
            | PyCollectionMethod::Len
            | PyCollectionMethod::GetIndex
            | PyCollectionMethod::DeleteIndex
            | PyCollectionMethod::Reverse
            | PyCollectionMethod::Copy
            | PyCollectionMethod::MaxLen
            | PyCollectionMethod::Items
            | PyCollectionMethod::Keys
            | PyCollectionMethod::Values
            | PyCollectionMethod::PopItem
            | PyCollectionMethod::MostCommon
            | PyCollectionMethod::Elements
            | PyCollectionMethod::RangeHasNext
            | PyCollectionMethod::RangeNext
            | PyCollectionMethod::RangeWalk
            | PyCollectionMethod::RangeLen
            | PyCollectionMethod::RangeStart
            | PyCollectionMethod::RangeStop
            | PyCollectionMethod::RangeStep
            | PyCollectionMethod::Slice
            | PyCollectionMethod::Reversed
            | PyCollectionMethod::Total => Self::new(Answer::Moves),
            PyCollectionMethod::Set | PyCollectionMethod::SetDefault => keyed().stores(args.get(1)),
            PyCollectionMethod::Update | PyCollectionMethod::SetEntries => keyed().merges(args),
            PyCollectionMethod::UpdateCounts
            | PyCollectionMethod::Subtract
            | PyCollectionMethod::SubtractCounts
            | PyCollectionMethod::Plus
            | PyCollectionMethod::Minus
            | PyCollectionMethod::Get
            | PyCollectionMethod::GetOr
            | PyCollectionMethod::GetOrInsert
            | PyCollectionMethod::GetItem
            | PyCollectionMethod::CounterDelete
            | PyCollectionMethod::MappingDelete
            | PyCollectionMethod::MappingPop
            | PyCollectionMethod::PopOr
            | PyCollectionMethod::MoveToEnd => keyed(),
            // Finds an item of a deque, or a key.
            PyCollectionMethod::Contains
            | PyCollectionMethod::Count
            | PyCollectionMethod::Index
            | PyCollectionMethod::Remove
            | PyCollectionMethod::Equals => Self::new(Answer::Compares),
        }
    }
}

/// Whether `operand` is the function `value` calls.
pub(crate) fn is_callee(value: &Rvalue, operand: &Operand) -> bool {
    matches!(value,
        Rvalue::ClosureCall { callee, .. }
        | Rvalue::ClosureCallSpread { callee, .. }
        | Rvalue::ClosureCallRest { callee, .. }
        if std::ptr::eq(callee, operand))
}
