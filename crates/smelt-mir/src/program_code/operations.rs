//! Which program code an operation may run, by what it is given.
//!
//! The match names every operation. There is no `_` arm: one added later does not
//! compile until it says what it may run.
//!
//! What an operation writes itself is [`Rvalue::mutated_receiver`]'s to say.

use smelt_hir::{BinOp, Symbol};

use crate::list_escape::rvalue_called_operands;
use crate::{Operand, Rvalue};

/// Program code an operation may run.
#[expect(
    clippy::redundant_pub_crate,
    reason = "`unreachable_pub` asks for the visibility this lint calls redundant"
)]
#[derive(Debug)]
pub(crate) enum Runs<'v> {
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
    /// What one of these values, or one it holds, makes itself a primitive with
    /// (`String(x)`, `xs.join()`, `JSON.stringify(x)`, `a + b`, `f"{x}"`).
    Converts(Vec<&'v Operand>),
    /// The `__eq__`, `__hash__` or `__lt__` of one of these values, or of one it holds
    /// (`item in items`, `d[k]`, `sorted(items)`).
    Compares(Vec<&'v Operand>),
    /// What the second value makes itself a property key of the first with.
    Names(&'v Operand, &'v Operand),
    /// Code that cannot be named here.
    Anything,
}

impl<'v> Runs<'v> {
    /// What `operation` may run; empty where it runs no program code.
    pub(crate) fn by(operation: &'v Rvalue) -> Vec<Self> {
        let mut runs = Self::named(operation);
        let has_named = runs
            .iter()
            .any(|code| matches!(code, Self::Invokes(..) | Self::Calls(_) | Self::Anything));
        if runs_code(operation) && !has_named {
            runs.push(Self::Anything);
        }
        runs
    }

    /// The same without the code that only the op table knows of.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each answer; every operation is named in one"
    )]
    fn named(operation: &'v Rvalue) -> Vec<Self> {
        match operation {
            Rvalue::ClosureCall { callee, args } => vec![Self::Invokes(callee, Some(args))],
            Rvalue::ClosureCallSpread { callee, .. } | Rvalue::ClosureCallRest { callee, .. } => {
                vec![Self::Invokes(callee, None)]
            }

            // A method picked at run time, or other code while this one waits.
            Rvalue::UnionMethod { .. }
            | Rvalue::BoundMethod { .. }
            | Rvalue::BoundField { .. }
            | Rvalue::ExternalClassInstance { .. }
            | Rvalue::Await(_)
            | Rvalue::GeneratorYield { .. } => vec![Self::Anything],
            Rvalue::PyCollectionOp { receiver, args, .. } => vec![Self::Compares(
                std::iter::once(receiver).chain(args).collect(),
            )],

            Rvalue::AsyncOp { args, .. } if args.is_empty() => vec![Self::Anything],
            Rvalue::RegexReplaceCallback { callback, .. } => vec![Self::Calls(vec![callback])],
            Rvalue::HostModuleCall { args, .. }
            | Rvalue::SqliteOp { args, .. }
            | Rvalue::ServerResponseOp { args, .. } => vec![Self::Calls(args.iter().collect())],
            Rvalue::AsyncOp { .. }
            | Rvalue::HostConstruct { .. }
            | Rvalue::ErasedFunctionMethodCall { .. }
            | Rvalue::ListCallback { .. }
            | Rvalue::ListReduce { .. }
            | Rvalue::ListFromLengthMap { .. } => {
                vec![Self::Calls(rvalue_called_operands(operation))]
            }
            // Without a function to compare by, JavaScript compares the texts.
            Rvalue::ListSort {
                list,
                comparator: None,
                key: None,
                ..
            }
            | Rvalue::ListSorted {
                list, key: None, ..
            } => vec![
                Self::Calls(rvalue_called_operands(operation)),
                Self::Compares(vec![list]),
                Self::Converts(vec![list]),
            ],
            Rvalue::ListSort { list, .. }
            | Rvalue::ListSorted { list, .. }
            | Rvalue::PySorted { list, .. }
            | Rvalue::PyListSort { list, .. }
            | Rvalue::PyExtremum { list, .. }
            | Rvalue::PythonListExtrema { list, .. } => vec![
                Self::Calls(rvalue_called_operands(operation)),
                Self::Compares(vec![list]),
            ],

            Rvalue::JsonStringify {
                value,
                replacer: Some(_),
                ..
            } => vec![Self::Anything, Self::Converts(vec![value])],
            Rvalue::JsonStringify { value, .. } => {
                vec![Self::OwnGetters(vec![value]), Self::Converts(vec![value])]
            }
            Rvalue::PrimitiveCast { operand: value, .. }
            | Rvalue::StringJoin { items: value, .. }
            | Rvalue::GlobalTextPush { piece: value, .. }
            | Rvalue::ConsoleText { value, .. }
            | Rvalue::PyStr { value }
            | Rvalue::PyRepr { value }
            | Rvalue::PyFormat { value, .. }
            | Rvalue::PyFormatDynamic { value, .. } => vec![Self::Converts(vec![value])],
            Rvalue::Binary {
                op: BinOp::And | BinOp::Or,
                ..
            } => Vec::new(),
            Rvalue::Binary { op, lhs, rhs } => {
                let is_equality = matches!(
                    op,
                    BinOp::Eq
                        | BinOp::NotEq
                        | BinOp::StrictEq
                        | BinOp::StrictNotEq
                        | BinOp::JsStrictEq
                        | BinOp::JsStrictNotEq
                );
                let mut runs = vec![Self::Compares(vec![lhs, rhs])];
                if !is_equality {
                    runs.push(Self::Converts(vec![lhs, rhs]));
                }
                runs
            }

            Rvalue::Set(items) => vec![Self::Compares(items.iter().collect())],
            Rvalue::Dict(entries) => {
                vec![Self::Compares(entries.iter().map(|(key, _)| key).collect())]
            }
            Rvalue::ListContains { list: held, .. }
            | Rvalue::ListSearch { list: held, .. }
            | Rvalue::ListIndex { list: held, .. }
            | Rvalue::ListCount { list: held, .. }
            | Rvalue::ListRemove { list: held, .. }
            | Rvalue::ListToSet { list: held }
            | Rvalue::ListPairsToDict { list: held }
            | Rvalue::TupleContains { tuple: held, .. }
            | Rvalue::TupleToSet { tuple: held }
            | Rvalue::SetContains { set: held, .. }
            | Rvalue::SetAdd { set: held, .. }
            | Rvalue::SetRemove { set: held, .. }
            | Rvalue::SetUpdate { set: held, .. }
            | Rvalue::SetDisjoint { left: held, .. }
            | Rvalue::SetRelation { left: held, .. }
            | Rvalue::SetBinary { left: held, .. }
            | Rvalue::DictSetDefault { key: held, .. }
            | Rvalue::DictPop { key: held, .. }
            | Rvalue::PythonDictRead { key: held, .. } => vec![Self::Compares(vec![held])],
            Rvalue::DictContainsKey { dict, key, .. }
            | Rvalue::DictGet { dict, key, .. }
            | Rvalue::DictSet { dict, key, .. }
            | Rvalue::DictRemoveKey { dict, key, .. } => {
                vec![Self::Names(dict, key), Self::Compares(vec![key])]
            }
            Rvalue::ReflectDefine { target, key, .. }
            | Rvalue::PropertyDescriptor {
                target,
                key: Some(key),
                ..
            } => vec![Self::Names(target, key)],

            Rvalue::ConcatSpread { value }
            | Rvalue::UnknownCast { value, .. }
            | Rvalue::ClaimedRead { value, .. }
            | Rvalue::PropertyReadAt { read: value, .. }
            | Rvalue::DictCopy { dict: value }
            | Rvalue::DictProjection { dict: value, .. }
            | Rvalue::StructuredClone { operand: value, .. } => vec![Self::OwnGetters(vec![value])],
            Rvalue::DictUpdate { dict, other, .. } => {
                vec![Self::OwnGetters(vec![other]), Self::Compares(vec![dict])]
            }
            Rvalue::RecordSpread { sources, .. } => vec![Self::Spreads(sources)],
            Rvalue::UrlSearchParamsNew { init } | Rvalue::HeadersNew { init } => {
                vec![Self::OwnGetters(init.iter().collect())]
            }
            Rvalue::ResponseNew {
                body,
                headers: given,
                ..
            } => vec![Self::OwnGetters(body.iter().chain(given).collect())],
            Rvalue::RequestNew { input, headers, .. } => vec![Self::OwnGetters(
                std::iter::once(input).chain(headers).collect(),
            )],

            Rvalue::DictAssign {
                target, sources, ..
            } => vec![Self::Accessors(
                std::iter::once(target).chain(sources).collect(),
            )],
            Rvalue::ReflectGet {
                target,
                receiver,
                key,
                ..
            } => vec![
                Self::Names(target, key),
                Self::Accessors(vec![target, receiver]),
            ],
            Rvalue::ReflectSet {
                target,
                receiver,
                key,
                ..
            } => vec![
                Self::Names(target, key),
                Self::Accessors(std::iter::once(target).chain(receiver).collect()),
            ],
            Rvalue::OptionalField { receiver, field } => vec![Self::Member(receiver, *field)],
            Rvalue::OptionalIndex {
                receiver, index, ..
            } => vec![Self::Element(receiver, index)],

            // It makes a value or reads what it is given, and what code it runs has no
            // name here: the op table says whether it runs any.
            Rvalue::Use(_)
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
            | Rvalue::PyValueMethod { .. }
            | Rvalue::GeneratorNext { .. }
            | Rvalue::GeneratorCollect { .. }
            | Rvalue::GeneratorTake { .. }
            | Rvalue::PyLibraryCall { .. }
            | Rvalue::AbortOp { .. }
            | Rvalue::StoreBack(_)
            | Rvalue::DictEntryPush { .. }
            | Rvalue::List(_)
            | Rvalue::Tuple(_)
            | Rvalue::Unary { .. }
            | Rvalue::Struct { .. }
            | Rvalue::Closure { .. }
            | Rvalue::GlobalGet { .. }
            | Rvalue::GlobalSet { .. }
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
            | Rvalue::SetClear { .. }
            | Rvalue::SetCopy { .. }
            | Rvalue::SetProjection { .. }
            | Rvalue::TextEncoderNew
            | Rvalue::TextDecoderNew { .. }
            | Rvalue::TextEncoderOp { .. }
            | Rvalue::TextDecoderOp { .. }
            | Rvalue::GlobalObject
            | Rvalue::TypedArrayNew { .. }
            | Rvalue::ByteArrayOp { .. }
            | Rvalue::UrlSearchParamsOp { .. }
            | Rvalue::PropertyDescriptor { key: None, .. }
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
            | Rvalue::ListSum { .. }
            | Rvalue::ListBoolFold { .. }
            | Rvalue::ListReversed { .. }
            | Rvalue::ListEnumerate { .. }
            | Rvalue::ListZip { .. }
            | Rvalue::ListRange { .. }
            | Rvalue::ListRandomChoice { .. }
            | Rvalue::DictClear { .. }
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
            | Rvalue::JsonIndent { .. }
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
            | Rvalue::SetPrototypeOf { .. }
            | Rvalue::TupleToList { .. }
            | Rvalue::ListToTuple { .. }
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
            | Rvalue::PyValueRead { .. }
            | Rvalue::BoundValue { .. }
            | Rvalue::PyValueTypeName { .. }
            | Rvalue::PyValueInstance { .. }
            | Rvalue::PythonListRead { .. }
            | Rvalue::PythonUnpack { .. }
            | Rvalue::PyExceptionNew { .. }
            | Rvalue::PyJsonDumps { .. }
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
            | Rvalue::ListPop { .. }
            | Rvalue::PyListPopAt { .. }
            | Rvalue::PyListDeleteAt { .. }
            | Rvalue::ListShift { .. } => Vec::new(),
        }
    }
}

/// Generates [`runs_code`] from the op table's `side_effect` facts.
macro_rules! define_runs_code {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        /// Whether `operation` runs source code that it is not handed as a function.
        #[expect(
            unused_variables,
            clippy::wildcard_enum_match_arm,
            reason = "each arm binds every field; `Runs::named` names the variants that are in no table"
        )]
        const fn runs_code(operation: &Rvalue) -> bool {
            match operation {
                $(
                    Rvalue::$name $({ $($field,)* })? => {
                        smelt_hir::op_side_effect!($($fact $fact_value)*)
                    }
                )*
                // `Runs::named` names the others.
                _ => false,
            }
        }
    };
}

smelt_hir::for_each_op!(define_runs_code);
