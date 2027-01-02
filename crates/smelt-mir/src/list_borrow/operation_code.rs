//! Which program code an operation may run, by what it is given.
//!
//! The match names every operation. There is no `_` arm: one added later does not
//! compile until it says what it may run. An operation taken for one that runs
//! nothing leaves an element lent while the code writes its list, and the program
//! stops with "already borrowed".
//!
//! What an operation writes itself is [`Rvalue::mutated_receiver`]'s to say, and
//! what it converts or compares [`super::rvalue_converted_operands`]'s and
//! [`rvalue_compared_operands`]'s.

use smelt_hir::{BinOp, PyJsonOption, Symbol};

use crate::list_escape::rvalue_called_operands;
use crate::{Operand, Rvalue};

/// The program code an operation may run.
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
#[derive(Debug)]
pub(crate) enum Runs<'v> {
    /// None.
    Nothing,
    /// This function, with these arguments when they are listed.
    Invokes(&'v Operand, Option<&'v [Operand]>),
    /// Those of these values that are functions, with arguments of its own.
    Calls(Vec<&'v Operand>),
    /// The getters that one of these objects stores as a property of its own.
    OwnGetters(Vec<&'v Operand>),
    /// The same, only where a literal that spreads these objects reads them.
    Spreads(&'v [Operand]),
    /// Any getter or setter that one of these objects has.
    Accessors(Vec<&'v Operand>),
    /// A getter of this member of the value.
    Member(&'v Operand, Symbol),
    /// A getter that the second value names.
    Element(&'v Operand, &'v Operand),
    /// Code that cannot be named here.
    Anything,
}

impl<'v> Runs<'v> {
    /// What `operation` may run.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each answer; every operation is named in one"
    )]
    pub(crate) fn by(operation: &'v Rvalue) -> Self {
        match operation {
            Rvalue::ClosureCall { callee, args } => Self::Invokes(callee, Some(args)),
            Rvalue::ClosureCallSpread { callee, .. } | Rvalue::ClosureCallRest { callee, .. } => {
                Self::Invokes(callee, None)
            }

            // A method or a constructor picked at run time, a setter, an iterator
            // or a listener the program wrote, or other code while this one waits.
            Rvalue::UnionMethod { .. }
            | Rvalue::BoundMethod { .. }
            | Rvalue::BoundField { .. }
            | Rvalue::ExternalClassInstance { .. }
            | Rvalue::Await(_)
            | Rvalue::GeneratorYield { .. }
            | Rvalue::AccessorSet { .. }
            | Rvalue::KeyedAccessorSet { .. }
            | Rvalue::Construct { .. }
            | Rvalue::ConstructSpread { .. }
            | Rvalue::ConstructLike { .. }
            | Rvalue::OptionalMethod { .. }
            | Rvalue::StaticDispatch { .. }
            | Rvalue::CallableObjectAssign { .. }
            | Rvalue::ObjectIntegritySet { .. }
            | Rvalue::ErasedPatternCall { .. }
            | Rvalue::ErasedIterate { .. }
            | Rvalue::ErasedIterableTake { .. }
            | Rvalue::ErasedArrayLike { .. }
            | Rvalue::EventEmitterOp { .. }
            | Rvalue::HttpServerOp { .. }
            | Rvalue::FastCheckRun { .. }
            | Rvalue::TestRuntimeCheck { .. }
            | Rvalue::PyMemoContains { .. }
            | Rvalue::PyMemoGet { .. }
            | Rvalue::PyMemoStore { .. }
            | Rvalue::PyCallBinding { .. }
            | Rvalue::PyCollectionNew { .. }
            | Rvalue::PyValueCall { .. }
            | Rvalue::PyValueMeasured { .. }
            | Rvalue::PyValueContains { .. }
            | Rvalue::PyValueUnpack { .. }
            | Rvalue::PyValueIterate { .. }
            | Rvalue::PyValueMethod { .. } => Self::Anything,
            // An iterator of the language's own runs no program code.
            Rvalue::GeneratorNext { builtin, .. }
            | Rvalue::GeneratorCollect { builtin, .. }
            | Rvalue::GeneratorTake { builtin, .. } => Self::anything_if(!*builtin),
            Rvalue::PyCollectionOp { method, .. } => Self::anything_if(method.has_effect()),
            Rvalue::PyLibraryCall { function, .. } => Self::anything_if(function.has_effect()),
            Rvalue::AsyncOp { args, .. } if args.is_empty() => Self::Anything,
            Rvalue::PyJsonDumps { options, .. } => {
                Self::anything_if(options.contains(&PyJsonOption::Default))
            }
            Rvalue::JsonStringify {
                replacer: Some(_), ..
            } => Self::Anything,

            Rvalue::RegexReplaceCallback { callback, .. } => Self::Calls([callback].into()),
            Rvalue::HostModuleCall { args, .. }
            | Rvalue::SqliteOp { args, .. }
            | Rvalue::ServerResponseOp { args, .. } => Self::Calls(args.iter().collect()),
            Rvalue::AsyncOp { .. }
            | Rvalue::HostConstruct { .. }
            | Rvalue::ErasedFunctionMethodCall { .. }
            | Rvalue::ListCallback { .. }
            | Rvalue::ListReduce { .. }
            | Rvalue::ListFromLengthMap { .. }
            | Rvalue::ListSort { .. }
            | Rvalue::ListSorted { .. }
            | Rvalue::PySorted { .. }
            | Rvalue::PyListSort { .. }
            | Rvalue::PyExtremum { .. }
            | Rvalue::PythonListExtrema { .. } => Self::Calls(rvalue_called_operands(operation)),

            Rvalue::ConcatSpread { value }
            | Rvalue::UnknownCast { value, .. }
            | Rvalue::ClaimedRead { value, .. }
            | Rvalue::PropertyReadAt { read: value, .. }
            | Rvalue::DictCopy { dict: value }
            | Rvalue::DictProjection { dict: value, .. }
            | Rvalue::StructuredClone { operand: value, .. }
            | Rvalue::DictUpdate { other: value, .. }
            | Rvalue::JsonStringify { value, .. } => Self::OwnGetters([value].into()),
            Rvalue::RecordSpread { sources, .. } => Self::Spreads(sources),
            Rvalue::UrlSearchParamsNew { init } | Rvalue::HeadersNew { init } => {
                Self::OwnGetters(init.iter().collect())
            }
            Rvalue::ResponseNew {
                body,
                headers: given,
                ..
            } => Self::OwnGetters(body.iter().chain(given).collect()),
            Rvalue::RequestNew { input, headers, .. } => {
                Self::OwnGetters(std::iter::once(input).chain(headers).collect())
            }

            Rvalue::DictAssign {
                target, sources, ..
            } => Self::Accessors(std::iter::once(target).chain(sources).collect()),
            Rvalue::ReflectGet {
                target, receiver, ..
            } => Self::Accessors([target, receiver].into()),
            Rvalue::ReflectSet {
                target, receiver, ..
            } => Self::Accessors(std::iter::once(target).chain(receiver).collect()),
            Rvalue::OptionalField { receiver, field } => Self::Member(receiver, *field),
            Rvalue::OptionalIndex {
                receiver, index, ..
            } => Self::Element(receiver, index),

            // It makes a value or reads what it is given.
            Rvalue::Use(_)
            | Rvalue::StoreBack(_)
            | Rvalue::DictEntryPush { .. }
            | Rvalue::List(_)
            | Rvalue::Set(_)
            | Rvalue::Dict(_)
            | Rvalue::Tuple(_)
            | Rvalue::Binary { .. }
            | Rvalue::Unary { .. }
            | Rvalue::Struct { .. }
            | Rvalue::Closure { .. }
            | Rvalue::GlobalGet { .. }
            | Rvalue::GlobalSet { .. }
            | Rvalue::GlobalTextPush { .. }
            | Rvalue::GeneratorFromProtocol { .. }
            | Rvalue::GeneratorDone { .. }
            | Rvalue::GeneratorStarted { .. }
            | Rvalue::GeneratorValue { .. }
            | Rvalue::GeneratorYielded { .. }
            | Rvalue::GeneratorCompleted { .. }
            | Rvalue::ThisRead
            | Rvalue::MethodPlaceholder
            | Rvalue::AccessorFunction { .. }
            | Rvalue::RequirePromiseReceiver { .. }
            | Rvalue::BindThis { .. }
            | Rvalue::BindOwnThis { .. }
            | Rvalue::Len { .. }
            | Rvalue::IsEmpty { .. }
            | Rvalue::FunctionName { .. }
            | Rvalue::FunctionNamedAs { .. }
            | Rvalue::NumericAbs { .. }
            | Rvalue::NumericRound { .. }
            | Rvalue::NumericExtrema { .. }
            | Rvalue::NumericHypot { .. }
            | Rvalue::NumericPredicate { .. }
            | Rvalue::NumericUnaryFunc { .. }
            | Rvalue::NumericPow { .. }
            | Rvalue::NumericAtan2 { .. }
            | Rvalue::NumericRandom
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
            | Rvalue::PresentValue { .. }
            | Rvalue::SymbolUnique { .. }
            | Rvalue::SymbolDescription { .. }
            | Rvalue::SymbolFor { .. }
            | Rvalue::SymbolDescribed { .. }
            | Rvalue::SymbolKeyFor { .. }
            | Rvalue::NumberToLocaleString { .. }
            | Rvalue::StringTrim { .. }
            | Rvalue::StringLocaleCompare { .. }
            | Rvalue::StringAffix { .. }
            | Rvalue::StringSearch { .. }
            | Rvalue::StringReplace { .. }
            | Rvalue::StringRemoveAffix { .. }
            | Rvalue::StringRepeat { .. }
            | Rvalue::StringFromCodes { .. }
            | Rvalue::StringPad { .. }
            | Rvalue::StringPredicate { .. }
            | Rvalue::GlobalPattern { .. }
            | Rvalue::RegexIsMatch { .. }
            | Rvalue::RegexReplace { .. }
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
            | Rvalue::ListContains { .. }
            | Rvalue::SetContains { .. }
            | Rvalue::SetDisjoint { .. }
            | Rvalue::SetRelation { .. }
            | Rvalue::SetAdd { .. }
            | Rvalue::SetRemove { .. }
            | Rvalue::SetClear { .. }
            | Rvalue::SetUpdate { .. }
            | Rvalue::SetCopy { .. }
            | Rvalue::SetBinary { .. }
            | Rvalue::SetProjection { .. }
            | Rvalue::TextEncoderNew
            | Rvalue::TextDecoderNew { .. }
            | Rvalue::TextEncoderOp { .. }
            | Rvalue::TextDecoderOp { .. }
            | Rvalue::GlobalObject
            | Rvalue::TypedArrayNew { .. }
            | Rvalue::ByteArrayOp { .. }
            | Rvalue::UrlSearchParamsOp { .. }
            | Rvalue::AbortOp { .. }
            | Rvalue::CryptoOp { .. }
            | Rvalue::FormDataNew
            | Rvalue::ErrorNew { .. }
            | Rvalue::FormDataOp { .. }
            | Rvalue::EventEmitterNew
            | Rvalue::ProcessEnvRead { .. }
            | Rvalue::ProcessEnv
            | Rvalue::ProcessArgv
            | Rvalue::ConsoleValue
            | Rvalue::ProcessStream { .. }
            | Rvalue::StreamWrite { .. }
            | Rvalue::HttpCreateServer { .. }
            | Rvalue::SqliteOpen { .. }
            | Rvalue::HttpCreateFetchServer { .. }
            | Rvalue::IncomingMessageOp { .. }
            | Rvalue::RequestOp { .. }
            | Rvalue::ResponseOp { .. }
            | Rvalue::HeadersOp { .. }
            | Rvalue::ListConcat { .. }
            | Rvalue::ListRepeat { .. }
            | Rvalue::ListSearch { .. }
            | Rvalue::ListFromLength { .. }
            | Rvalue::ListWithCapacity { .. }
            | Rvalue::ArrayLength { .. }
            | Rvalue::ListSlice { .. }
            | Rvalue::ListSplice { .. }
            | Rvalue::ListResize { .. }
            | Rvalue::ListVacate { .. }
            | Rvalue::ListWith { .. }
            | Rvalue::ListFlat { .. }
            | Rvalue::ListProjection { .. }
            | Rvalue::ListCopy { .. }
            | Rvalue::ListCount { .. }
            | Rvalue::ListSum { .. }
            | Rvalue::ListBoolFold { .. }
            | Rvalue::ListReversed { .. }
            | Rvalue::ListEnumerate { .. }
            | Rvalue::ListZip { .. }
            | Rvalue::ListRange { .. }
            | Rvalue::ListRandomChoice { .. }
            | Rvalue::ListIndex { .. }
            | Rvalue::TupleContains { .. }
            | Rvalue::DictContainsKey { .. }
            | Rvalue::DictSet { .. }
            | Rvalue::DictRemoveKey { .. }
            | Rvalue::DictGet { .. }
            | Rvalue::DictSetDefault { .. }
            | Rvalue::DictClear { .. }
            | Rvalue::DictPop { .. }
            | Rvalue::DictPopItem { .. }
            | Rvalue::RemovalCount { .. }
            | Rvalue::EnumeratedKeyKept { .. }
            | Rvalue::WalkGoesOn { .. }
            | Rvalue::CollectionNext { .. }
            | Rvalue::CheckedCollectionNext { .. }
            | Rvalue::CollectionAt { .. }
            | Rvalue::CollectionIterator { .. }
            | Rvalue::ListIterator { .. }
            | Rvalue::StringSplit { .. }
            | Rvalue::StringChars { .. }
            | Rvalue::PyStrByteLen { .. }
            | Rvalue::PyStrCharAt { .. }
            | Rvalue::PyStrSlice { .. }
            | Rvalue::StringJoin { .. }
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
            | Rvalue::FastCheckNamespace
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
            | Rvalue::ObjectIntegrityTest { .. }
            | Rvalue::ObjectIntegrityGuard { .. }
            | Rvalue::WeakCollection { .. }
            | Rvalue::DateSetTime { .. }
            | Rvalue::DateSetPart { .. }
            | Rvalue::UrlField { .. }
            | Rvalue::BlobFromParts { .. }
            | Rvalue::BlobOp { .. }
            | Rvalue::BuiltinNamespace { .. }
            | Rvalue::UnmodeledImport
            | Rvalue::ArgumentsObject { .. }
            | Rvalue::HostGlobalRead { .. }
            | Rvalue::HostGlobalWrite { .. }
            | Rvalue::HostGlobalPresent { .. }
            | Rvalue::FunctionTableLookup { .. }
            | Rvalue::InstanceOf { .. }
            | Rvalue::ClassValue { .. }
            | Rvalue::InstanceOfValue { .. }
            | Rvalue::UnknownIs { .. }
            | Rvalue::UnionArmTest { .. }
            | Rvalue::TypeofValue { .. }
            | Rvalue::PrototypeSentinel { .. }
            | Rvalue::BoxPrimitive { .. }
            | Rvalue::ObjectFromPrototype { .. }
            | Rvalue::DefineProperties { .. }
            | Rvalue::ReflectDefine { .. }
            | Rvalue::PropertyDescriptor { .. }
            | Rvalue::SetPrototypeOf { .. }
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
            | Rvalue::PropertyKept { .. }
            | Rvalue::MethodCheck { .. }
            | Rvalue::PythonDictRead { .. }
            | Rvalue::PyValueRead { .. }
            | Rvalue::BoundValue { .. }
            | Rvalue::PyValueTypeName { .. }
            | Rvalue::PyValueInstance { .. }
            | Rvalue::PythonListRead { .. }
            | Rvalue::PythonUnpack { .. }
            | Rvalue::PyExceptionNew { .. }
            | Rvalue::PyStr { .. }
            | Rvalue::PyRepr { .. }
            | Rvalue::PyJsonLoads { .. }
            | Rvalue::PyExceptionArgs { .. }
            | Rvalue::PyExceptionTypeName { .. }
            | Rvalue::PyExceptionClassOf { .. }
            | Rvalue::PyExceptionClassNew { .. }
            | Rvalue::PyExceptionClassBelow { .. }
            | Rvalue::PyExceptionClassName { .. }
            | Rvalue::PyExceptionContext { .. }
            | Rvalue::PyExceptionHandling { .. }
            | Rvalue::PyExceptionTraceback { .. }
            | Rvalue::PyWrite { .. }
            | Rvalue::PyExceptionValue { .. }
            | Rvalue::PyExceptionCaughtBy { .. }
            | Rvalue::PyExceptionArgsNew { .. }
            | Rvalue::PyBytesLiteral { .. }
            | Rvalue::PyExceptionFromInstance { .. }
            | Rvalue::PyExceptionInstance { .. }
            | Rvalue::PyExceptionDefaultText { .. }
            | Rvalue::PythonSequenceRead { .. }
            | Rvalue::PyListStoreAt { .. }
            | Rvalue::PythonStepSlice { .. }
            | Rvalue::Base64Transcode { .. }
            | Rvalue::RegExpCompile { .. }
            | Rvalue::DataViewAccess { .. }
            | Rvalue::BigIntCall { .. }
            | Rvalue::PyStrCall { .. }
            | Rvalue::PyNumericCall { .. }
            | Rvalue::UrlNew { .. }
            | Rvalue::JsonParse { .. }
            | Rvalue::OptionalCoalesce { .. }
            | Rvalue::OptionalDefault { .. }
            | Rvalue::ListPush { .. }
            | Rvalue::ListExtend { .. }
            | Rvalue::ListInsert { .. }
            | Rvalue::ListUnshift { .. }
            | Rvalue::ListReverse { .. }
            | Rvalue::ListFill { .. }
            | Rvalue::ListCopyWithin { .. }
            | Rvalue::PythonSliceDelete { .. }
            | Rvalue::PythonSliceAssign { .. }
            | Rvalue::ListClear { .. }
            | Rvalue::ListRemove { .. }
            | Rvalue::ListPop { .. }
            | Rvalue::PyFormat { .. }
            | Rvalue::PyFormatDynamic { .. }
            | Rvalue::PyListPopAt { .. }
            | Rvalue::PyListDeleteAt { .. }
            | Rvalue::ListShift { .. } => Self::Nothing,
        }
    }

    /// [`Self::Anything`] where `runs`.
    const fn anything_if(runs: bool) -> Self {
        if runs { Self::Anything } else { Self::Nothing }
    }
}

/// The object and the key, for an operation that finds a property by a value that
/// is made a key first.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the operations with a key are listed"
)]
pub(super) const fn rvalue_property_key(value: &Rvalue) -> Option<(&Operand, &Operand)> {
    match value {
        Rvalue::DictContainsKey {
            dict: object, key, ..
        }
        | Rvalue::DictGet {
            dict: object, key, ..
        }
        | Rvalue::DictSet {
            dict: object, key, ..
        }
        | Rvalue::DictRemoveKey {
            dict: object, key, ..
        }
        | Rvalue::ReflectGet {
            target: object,
            key,
            ..
        }
        | Rvalue::ReflectSet {
            target: object,
            key,
            ..
        }
        | Rvalue::ReflectDefine {
            target: object,
            key,
            ..
        }
        | Rvalue::PropertyDescriptor {
            target: object,
            key: Some(key),
            ..
        } => Some((object, key)),
        _ => None,
    }
}

/// The operands that `value` compares, or looks up by what they are equal to
/// (`item in items`, `d[k]`, `sorted(items)`): what they hold answers with its own
/// `__eq__`, `__hash__` or `__lt__`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the values that compare are listed; the others compare nothing"
)]
pub(super) fn rvalue_compared_operands(value: &Rvalue) -> Vec<&Operand> {
    match value {
        Rvalue::Binary { op, lhs, rhs } if !matches!(op, BinOp::And | BinOp::Or) => vec![lhs, rhs],
        Rvalue::Set(items) => items.iter().collect(),
        Rvalue::Dict(entries) => entries.iter().map(|(key, _)| key).collect(),
        Rvalue::ListContains { list, .. }
        | Rvalue::ListSearch { list, .. }
        | Rvalue::ListIndex { list, .. }
        | Rvalue::ListCount { list, .. }
        | Rvalue::ListRemove { list, .. }
        | Rvalue::ListSort { list, .. }
        | Rvalue::ListSorted { list, .. }
        | Rvalue::PySorted { list, .. }
        | Rvalue::PyListSort { list, .. }
        | Rvalue::PyExtremum { list, .. }
        | Rvalue::PythonListExtrema { list, .. }
        | Rvalue::ListToSet { list }
        | Rvalue::ListPairsToDict { list } => vec![list],
        Rvalue::TupleContains { tuple, .. } | Rvalue::TupleToSet { tuple } => vec![tuple],
        Rvalue::SetContains { set, .. }
        | Rvalue::SetAdd { set, .. }
        | Rvalue::SetRemove { set, .. }
        | Rvalue::SetUpdate { set, .. } => vec![set],
        Rvalue::SetDisjoint { left, .. }
        | Rvalue::SetRelation { left, .. }
        | Rvalue::SetBinary { left, .. } => vec![left],
        Rvalue::DictContainsKey { key, .. }
        | Rvalue::DictGet { key, .. }
        | Rvalue::DictSet { key, .. }
        | Rvalue::DictSetDefault { key, .. }
        | Rvalue::DictRemoveKey { key, .. }
        | Rvalue::DictPop { key, .. }
        | Rvalue::PythonDictRead { key, .. } => vec![key],
        Rvalue::DictUpdate { dict, .. } => vec![dict],
        Rvalue::PyCollectionOp { receiver, args, .. } => {
            std::iter::once(receiver).chain(args).collect()
        }
        _ => Vec::new(),
    }
}
