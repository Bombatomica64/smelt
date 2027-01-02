//! Which operands an operation holds on to, and which it only looks at.
//!
//! An operation that holds on to a value needs one it owns: it stores it, hands
//! it to code that may, gives it back as its own result, or makes its result of
//! what the value holds. For every other
//! operand a reference does.
//!
//! The match names every operation. There is no `_` arm: one added later does not
//! compile until it is given an answer. For copies a wrong answer changes no result: a value
//! taken for looked at that is held on to is cloned by the emitter where it is
//! used, and one taken for held on to is copied without need.
//!
//! The reads of a claimed number ask here too (`lower/passes/wide_reads.rs`): an
//! operand that is held on to is never the number JavaScript converts a missing value
//! to. There an operand taken for looked at stores that `NaN` instead of throwing.

use smelt_hir::{BinOp, DictProjectionOp, PrimitiveCastOp, SetProjectionOp};

use crate::{Operand, Rvalue};

/// Whether `operation` makes its result of what a value it is given holds, and
/// keeps no more of it: it can read that where another list keeps the value.
pub(super) const fn takes_contents(operation: &Rvalue) -> bool {
    matches!(
        operation,
        Rvalue::ListConcat { .. }
            | Rvalue::ListSlice { .. }
            | Rvalue::ListCopy { .. }
            | Rvalue::SetProjection { .. }
            | Rvalue::DictProjection { .. }
            | Rvalue::Binary { .. }
            | Rvalue::UnknownCast { .. }
    )
}

/// The operands an operation holds on to.
#[derive(Clone, Debug)]
pub enum Held<'mir> {
    /// None: it only looks at them.
    None,
    /// Every one.
    All,
    /// These.
    These(Vec<&'mir Operand>),
}

impl<'mir> Held<'mir> {
    /// Whether `operand`, one of the operation's, is held on to.
    #[must_use]
    pub fn holds(&self, operand: &Operand) -> bool {
        match self {
            Self::None => false,
            Self::All => true,
            Self::These(held) => held.iter().any(|one| std::ptr::eq(*one, operand)),
        }
    }

    /// The operands `operation` holds on to.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each answer; every operation is named in one"
    )]
    #[must_use]
    pub fn by(operation: &'mir Rvalue) -> Self {
        match operation {
            // It stores them, hands them on, or its result is one of them.
            Rvalue::Use(_)
            | Rvalue::StoreBack(_)
            | Rvalue::List(_)
            | Rvalue::Set(_)
            | Rvalue::Dict(_)
            | Rvalue::Tuple(_)
            | Rvalue::Struct { .. }
            | Rvalue::Closure { .. }
            | Rvalue::ExternalClassInstance { .. }
            | Rvalue::GlobalSet { .. }
            | Rvalue::Await(_)
            | Rvalue::GeneratorFromProtocol { .. }
            | Rvalue::GeneratorYielded { .. }
            | Rvalue::GeneratorCompleted { .. }
            | Rvalue::AccessorFunction { .. }
            | Rvalue::BindThis { .. }
            | Rvalue::BindOwnThis { .. }
            | Rvalue::ConcatSpread { .. }
            | Rvalue::CallableObjectAssign { .. }
            | Rvalue::HttpCreateServer { .. }
            | Rvalue::HttpCreateFetchServer { .. }
            | Rvalue::ResponseNew { .. }
            | Rvalue::RequestNew { .. }
            | Rvalue::ClassValue { .. }
            | Rvalue::StaticDispatch { .. }
            | Rvalue::HostConstruct { .. }
            | Rvalue::ArgumentsObject { .. }
            | Rvalue::HostGlobalWrite { .. }
            | Rvalue::BoxPrimitive { .. }
            | Rvalue::UnknownCast { .. }
            | Rvalue::ClaimedRead { .. }
            | Rvalue::PropertyReadAt { .. }
            | Rvalue::ObjectFromPrototype { .. }
            | Rvalue::SetPrototypeOf { .. }
            | Rvalue::ErasedArrayLike { .. }
            | Rvalue::ErasedIterate { .. }
            | Rvalue::PresentValue { .. }
            | Rvalue::PyValueRead { .. }
            | Rvalue::BoundValue { .. }
            | Rvalue::OptionalCoalesce { .. }
            | Rvalue::OptionalDefault { .. }
            | Rvalue::AsyncOp { .. }
            | Rvalue::TestRuntimeCheck { .. }
            | Rvalue::VitestMockFn { .. }
            | Rvalue::VitestSpyOn { .. }
            | Rvalue::VitestAsymmetricEqual { .. }
            | Rvalue::PyMemoStore { .. }
            | Rvalue::PyCollectionNew { .. }
            | Rvalue::PyExceptionNew { .. }
            | Rvalue::PyExceptionArgsNew { .. }
            | Rvalue::PyExceptionFromInstance { .. }
            | Rvalue::PyCallBinding { .. }
            | Rvalue::CollectionIterator { .. }
            | Rvalue::ListIterator { .. }
            | Rvalue::WeakCollection { .. }
            | Rvalue::ObjectIntegritySet { .. }
            | Rvalue::BlobFromParts { .. }
            | Rvalue::HostModuleCall { .. }
            | Rvalue::TypedArrayNew { .. }
            | Rvalue::AbortOp { .. }
            | Rvalue::FastCheckRun { .. } => Self::All,

            // It looks at what it works on and holds on to what it is given.
            Rvalue::DictEntryPush { item, .. } => Self::These([item].into()),
            Rvalue::GeneratorYield { value, .. } => Self::These([value].into()),
            Rvalue::UnionMethod { args, .. } | Rvalue::BoundMethod { args, .. } => {
                Self::These(args.iter().collect())
            }
            Rvalue::Construct { args, .. }
            | Rvalue::ConstructLike { args, .. }
            | Rvalue::ClosureCall { args, .. }
            | Rvalue::ErasedFunctionMethodCall { args, .. }
            | Rvalue::OptionalMethod { args, .. }
            | Rvalue::EventEmitterOp { args, .. }
            | Rvalue::SqliteOp { args, .. }
            | Rvalue::HttpServerOp { args, .. }
            | Rvalue::ServerResponseOp { args, .. }
            | Rvalue::RequestOp { args, .. }
            | Rvalue::ResponseOp { args, .. }
            | Rvalue::HeadersOp { args, .. }
            | Rvalue::FormDataOp { args, .. }
            | Rvalue::BlobOp { args, .. }
            | Rvalue::UrlSearchParamsOp { args, .. }
            | Rvalue::ByteArrayOp { args, .. }
            | Rvalue::VitestMockCalledWith { args, .. }
            | Rvalue::ObjectIntegrityGuard { args, .. }
            | Rvalue::PyValueMethod { args, .. }
            | Rvalue::PyCollectionOp { args, .. } => Self::These(args.iter().collect()),
            Rvalue::ReflectGet { receiver, .. } => Self::These([receiver].into()),
            Rvalue::ReflectSet {
                value, receiver, ..
            } => Self::These(receiver.iter().chain([value]).collect()),
            Rvalue::AccessorSet { value, .. }
            | Rvalue::KeyedAccessorSet { value, .. }
            | Rvalue::ListFill { value, .. } => Self::These([value].into()),
            Rvalue::SetAdd { item, .. }
            | Rvalue::ListPush { item, .. }
            | Rvalue::ListInsert { item, .. } => Self::These([item].into()),
            Rvalue::ListSplice { items, .. } | Rvalue::ListUnshift { items, .. } => {
                Self::These(items.iter().map(|part| &part.value).collect())
            }
            // The new list takes over the items of one that is not used again, and
            // the text that is added to grows where it is.
            Rvalue::ListConcat { left, right } => Self::These([left, right].into()),
            Rvalue::ListSlice { list, .. } | Rvalue::ListCopy { list } => {
                Self::These([list].into())
            }
            // The item of a step that is not read again is taken out of it.
            Rvalue::GeneratorValue { result } => Self::These([result].into()),
            Rvalue::ListWith { list, value, .. } => Self::These([list, value].into()),
            Rvalue::SetProjection {
                op: SetProjectionOp::Values,
                set,
            } => Self::These([set].into()),
            Rvalue::DictProjection {
                op: DictProjectionOp::Values,
                dict,
            } => Self::These([dict].into()),
            Rvalue::Binary {
                op: BinOp::Add,
                lhs,
                ..
            } => Self::These([lhs].into()),
            Rvalue::DictGet { default, .. } | Rvalue::DictPop { default, .. } => {
                Self::These(default.iter().collect())
            }
            Rvalue::DictAssign { target, .. } | Rvalue::DefineProperties { target, .. } => {
                Self::These([target].into())
            }
            Rvalue::GeneratorNext { value, .. } => Self::These(value.iter().collect()),
            Rvalue::ClosureCallSpread { args, .. } | Rvalue::ConstructSpread { args, .. } => {
                Self::These([args].into())
            }
            Rvalue::ClosureCallRest { items, .. } => Self::These(items.iter().collect()),
            Rvalue::FunctionNamedAs { function, .. } => Self::These([function].into()),
            Rvalue::ListReduce { initial, .. } => Self::These(initial.iter().collect()),
            Rvalue::DictSet { key, value, .. } => Self::These([key, value].into()),
            Rvalue::DictSetDefault { key, default, .. } => Self::These([key, default].into()),
            Rvalue::RecordSpread { entries, .. } => {
                Self::These(entries.iter().map(|(_, held)| held).collect())
            }
            Rvalue::ErrorNew {
                values, options, ..
            } => Self::These(values.iter().chain(options).collect()),
            Rvalue::VitestMockLastResolvedWith { expected, .. } => Self::These([expected].into()),

            // It is given none.
            Rvalue::GlobalGet { .. }
            | Rvalue::ThisRead
            | Rvalue::MethodPlaceholder
            | Rvalue::RequirePromiseReceiver { .. }
            | Rvalue::NumericRandom
            | Rvalue::TextEncoderNew
            | Rvalue::GlobalObject
            | Rvalue::FormDataNew
            | Rvalue::EventEmitterNew
            | Rvalue::ProcessEnvRead { .. }
            | Rvalue::ProcessEnv
            | Rvalue::ProcessArgv
            | Rvalue::ConsoleValue
            | Rvalue::ProcessStream { .. }
            | Rvalue::DateNow
            | Rvalue::DateResetNow
            | Rvalue::DateResetTimezoneOffset
            | Rvalue::FastCheckNamespace
            | Rvalue::VitestRestoreAllMocks
            | Rvalue::BuiltinNamespace { .. }
            | Rvalue::UnmodeledImport
            | Rvalue::HostGlobalRead { .. }
            | Rvalue::HostGlobalPresent { .. }
            | Rvalue::PyExceptionClassNew { .. } => Self::None,

            // `String(text)` is that text.
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToString,
                ..
            } => Self::All,

            // It looks: the result is made by it, or read out of one of them.
            Rvalue::Binary { .. }
            | Rvalue::Unary { .. }
            | Rvalue::BoundField { .. }
            | Rvalue::GlobalTextPush { .. }
            | Rvalue::GeneratorCollect { .. }
            | Rvalue::GeneratorTake { .. }
            | Rvalue::GeneratorDone { .. }
            | Rvalue::GeneratorStarted { .. }
            | Rvalue::OptionalField { .. }
            | Rvalue::OptionalIndex { .. }
            | Rvalue::Len { .. }
            | Rvalue::IsEmpty { .. }
            | Rvalue::FunctionName { .. }
            | Rvalue::NumericAbs { .. }
            | Rvalue::NumericRound { .. }
            | Rvalue::NumericExtrema { .. }
            | Rvalue::NumericHypot { .. }
            | Rvalue::NumericPredicate { .. }
            | Rvalue::NumericUnaryFunc { .. }
            | Rvalue::NumericPow { .. }
            | Rvalue::NumericAtan2 { .. }
            | Rvalue::NumericRandomInt { .. }
            | Rvalue::NumericToStringRadix { .. }
            | Rvalue::NumericFormat { .. }
            | Rvalue::ParseIntRadix { .. }
            | Rvalue::PrimitiveCast { .. }
            | Rvalue::StringCase { .. }
            | Rvalue::StringIsWellFormed { .. }
            | Rvalue::StringToWellFormed { .. }
            | Rvalue::StringNormalize { .. }
            | Rvalue::StringNormalizeTo { .. }
            | Rvalue::ObjectToStringTag { .. }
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
            | Rvalue::PropertyKept { .. }
            | Rvalue::ListContains { .. }
            | Rvalue::SetContains { .. }
            | Rvalue::SetDisjoint { .. }
            | Rvalue::SetRelation { .. }
            | Rvalue::SetRemove { .. }
            | Rvalue::SetClear { .. }
            | Rvalue::SetUpdate { .. }
            | Rvalue::SetCopy { .. }
            | Rvalue::SetBinary { .. }
            | Rvalue::SetProjection { .. }
            | Rvalue::HeadersNew { .. }
            | Rvalue::UrlSearchParamsNew { .. }
            | Rvalue::TextDecoderNew { .. }
            | Rvalue::TextEncoderOp { .. }
            | Rvalue::TextDecoderOp { .. }
            | Rvalue::DateFormatNew { .. }
            | Rvalue::DateFormatOp { .. }
            | Rvalue::DateFormatLocales { .. }
            | Rvalue::CryptoOp { .. }
            | Rvalue::StreamWrite { .. }
            | Rvalue::SqliteOpen { .. }
            | Rvalue::IncomingMessageOp { .. }
            | Rvalue::ListRepeat { .. }
            | Rvalue::ListSearch { .. }
            | Rvalue::ListCallback { .. }
            | Rvalue::ListFromLength { .. }
            | Rvalue::ListWithCapacity { .. }
            | Rvalue::ArrayLength { .. }
            | Rvalue::ListFromLengthMap { .. }
            | Rvalue::ListResize { .. }
            | Rvalue::ListVacate { .. }
            | Rvalue::ListFlat { .. }
            | Rvalue::ListProjection { .. }
            | Rvalue::ListCount { .. }
            | Rvalue::ListSum { .. }
            | Rvalue::ListBoolFold { .. }
            | Rvalue::ListSorted { .. }
            | Rvalue::ListReversed { .. }
            | Rvalue::ListEnumerate { .. }
            | Rvalue::ListZip { .. }
            | Rvalue::ListRange { .. }
            | Rvalue::ListRandomChoice { .. }
            | Rvalue::ListIndex { .. }
            | Rvalue::TupleContains { .. }
            | Rvalue::DictContainsKey { .. }
            | Rvalue::DictRemoveKey { .. }
            | Rvalue::DictClear { .. }
            | Rvalue::DictPopItem { .. }
            | Rvalue::PyMemoContains { .. }
            | Rvalue::PyMemoGet { .. }
            | Rvalue::DictUpdate { .. }
            | Rvalue::DictCopy { .. }
            | Rvalue::DictProjection { .. }
            | Rvalue::RemovalCount { .. }
            | Rvalue::EnumeratedKeyKept { .. }
            | Rvalue::WalkGoesOn { .. }
            | Rvalue::CollectionNext { .. }
            | Rvalue::CheckedCollectionNext { .. }
            | Rvalue::CollectionAt { .. }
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
            | Rvalue::DateSetNow { .. }
            | Rvalue::DateTimezoneOffset { .. }
            | Rvalue::DateSetTimezoneOffset { .. }
            | Rvalue::VitestMockCalledTimes { .. }
            | Rvalue::DateTimezoneContext { .. }
            | Rvalue::DateToIsoString { .. }
            | Rvalue::DateToString { .. }
            | Rvalue::DateToUtcString { .. }
            | Rvalue::DateFromParts { .. }
            | Rvalue::DateFromValue { .. }
            | Rvalue::DateGetPart { .. }
            | Rvalue::ObjectIntegrityTest { .. }
            | Rvalue::DateSetTime { .. }
            | Rvalue::DateSetPart { .. }
            | Rvalue::UrlField { .. }
            | Rvalue::ReflectDefine { .. }
            | Rvalue::PropertyDescriptor { .. }
            | Rvalue::PyLibraryCall { .. }
            | Rvalue::PyBytesLiteral { .. }
            | Rvalue::FunctionTableLookup { .. }
            | Rvalue::InstanceOf { .. }
            | Rvalue::InstanceOfValue { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::UnionArmTest { .. }
            | Rvalue::TypeofValue { .. }
            | Rvalue::PrototypeSentinel { .. }
            | Rvalue::ErasedIterableTake { .. }
            | Rvalue::ListToSet { .. }
            | Rvalue::ListPairsToDict { .. }
            | Rvalue::TupleToList { .. }
            | Rvalue::ListToTuple { .. }
            | Rvalue::TupleToSet { .. }
            | Rvalue::TupleIndex { .. }
            | Rvalue::TupleSlice { .. }
            | Rvalue::UriTranscode { .. }
            | Rvalue::UrlOp { .. }
            | Rvalue::PythonDivision { .. }
            | Rvalue::BindingCheck { .. }
            | Rvalue::ListCheck { .. }
            | Rvalue::PropertyWriteCheck { .. }
            | Rvalue::PropertyReadCheck { .. }
            | Rvalue::MethodCheck { .. }
            | Rvalue::PythonDictRead { .. }
            | Rvalue::PyValueCall { .. }
            | Rvalue::PyValueMeasured { .. }
            | Rvalue::PyValueContains { .. }
            | Rvalue::PyValueUnpack { .. }
            | Rvalue::PyValueIterate { .. }
            | Rvalue::PyValueTypeName { .. }
            | Rvalue::PyValueInstance { .. }
            | Rvalue::PythonListRead { .. }
            | Rvalue::PythonUnpack { .. }
            | Rvalue::PyStr { .. }
            | Rvalue::PyRepr { .. }
            | Rvalue::PyJsonDumps { .. }
            | Rvalue::PyJsonLoads { .. }
            | Rvalue::PyExceptionArgs { .. }
            | Rvalue::PyExceptionTypeName { .. }
            | Rvalue::PyExceptionClassOf { .. }
            | Rvalue::PyExceptionClassBelow { .. }
            | Rvalue::PyExceptionClassName { .. }
            | Rvalue::PyExceptionContext { .. }
            | Rvalue::PyExceptionHandling { .. }
            | Rvalue::PyExceptionTraceback { .. }
            | Rvalue::PyWrite { .. }
            | Rvalue::PyExceptionValue { .. }
            | Rvalue::PyExceptionCaughtBy { .. }
            | Rvalue::PyExceptionInstance { .. }
            | Rvalue::PyExceptionDefaultText { .. }
            | Rvalue::PythonSequenceRead { .. }
            | Rvalue::PythonListExtrema { .. }
            | Rvalue::PyListStoreAt { .. }
            | Rvalue::PySorted { .. }
            | Rvalue::PyExtremum { .. }
            | Rvalue::PythonStepSlice { .. }
            | Rvalue::Base64Transcode { .. }
            | Rvalue::RegExpCompile { .. }
            | Rvalue::DataViewAccess { .. }
            | Rvalue::BigIntCall { .. }
            | Rvalue::PyStrCall { .. }
            | Rvalue::PyNumericCall { .. }
            | Rvalue::UrlNew { .. }
            | Rvalue::JsonParse { .. }
            | Rvalue::ListExtend { .. }
            | Rvalue::ListReverse { .. }
            | Rvalue::ListCopyWithin { .. }
            | Rvalue::PythonSliceDelete { .. }
            | Rvalue::PythonSliceAssign { .. }
            | Rvalue::ListClear { .. }
            | Rvalue::ListRemove { .. }
            | Rvalue::PyListSort { .. }
            | Rvalue::ListSort { .. }
            | Rvalue::ListPop { .. }
            | Rvalue::PyFormat { .. }
            | Rvalue::PyFormatDynamic { .. }
            | Rvalue::PyListPopAt { .. }
            | Rvalue::PyListDeleteAt { .. }
            | Rvalue::ListShift { .. } => Self::None,
        }
    }
}

/// Whether `operation` reads a value of a type parameter by converting it.
///
/// The one thing a program does with such a value as it is, is to hand it on.
/// Every other operation asks what it is, of the erased value it converts to,
/// and the conversion takes the value. A test of membership does not: it asks
/// the type whether two of its values are the same.
pub(super) const fn converts_a_parameter(operation: &Rvalue) -> bool {
    !matches!(
        operation,
        Rvalue::ListContains { .. }
            | Rvalue::ListSearch { .. }
            | Rvalue::ListCount { .. }
            | Rvalue::ListRemove { .. }
            | Rvalue::SetContains { .. }
            | Rvalue::SetRemove { .. }
            | Rvalue::DictContainsKey { .. }
            | Rvalue::DictRemoveKey { .. }
            | Rvalue::DictGet { .. }
            | Rvalue::DictPop { .. }
            | Rvalue::WeakCollection { .. }
            | Rvalue::TupleContains { .. }
    )
}
