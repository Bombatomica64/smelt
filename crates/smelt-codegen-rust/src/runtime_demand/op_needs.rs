//! What each MIR operation demands of the runtime.
//!
//! The demand is a codegen fact: [`Need`] names runtime families and backend
//! crates, which neither HIR nor MIR knows about. The match is exhaustive, so a
//! new op does not compile until it says what it needs.

use super::{Need, RuntimeDemand};
use smelt_hir::{PyJsonOption, PyValueMeasure};
use smelt_mir::{Constant, Operand, Rvalue};

impl RuntimeDemand {
    /// Records what one rvalue demands, whether it is assigned or is the callee
    /// of a call terminator.
    pub(super) fn scan_rvalue(&mut self, rvalue: &Rvalue) {
        match rvalue {
            // A name the emitter cannot decide statically is read from the
            // typed-function name table (`emitter::function_name`).
            Rvalue::FunctionName { .. } => {
                self.add(Need::FunctionNames);
            }
            // A memoized function's store: one per function, bounded or not.
            Rvalue::PyMemoContains { cache, .. }
            | Rvalue::PyMemoGet { cache, .. }
            | Rvalue::PyMemoStore { cache, .. } => {
                self.add(if cache.capacity.is_some() {
                    Need::PyLruCache
                } else {
                    Need::PyMemo
                });
            }
            Rvalue::ThisRead => {
                self.add(Need::ThisRead);
            }
            Rvalue::RequirePromiseReceiver { .. } => {
                self.add(Need::ThisRead);
                self.add(Need::PromiseReceiver);
            }
            Rvalue::BindThis { .. }
            | Rvalue::BindOwnThis { .. }
            | Rvalue::ErasedFunctionMethodCall { .. } => {
                self.add(Need::ThisChannel);
            }
            Rvalue::Construct { .. } | Rvalue::ConstructSpread { .. } => {
                self.add(Need::Construct);
            }
            Rvalue::ConstructLike { .. } => {
                self.add(Need::Construct);
            }
            Rvalue::NumericRound { op, .. } => {
                if matches!(op, smelt_hir::NumericRoundOp::Round) {
                    self.add(Need::MathRound);
                }
            }
            // `Math.max`/`Math.min` on numbers (`smelt_math_max`).
            Rvalue::NumericExtrema { .. } => {
                self.add(Need::MathExtrema);
            }
            Rvalue::NumericRandom => {
                self.add(Need::DepRand);
            }
            Rvalue::NumericRandomInt { .. } => {
                self.add(Need::DepRand);
            }
            Rvalue::ParseIntRadix { .. } => {
                self.add(Need::ParseNumber);
            }
            Rvalue::PrimitiveCast { op, .. } => {
                if matches!(op, smelt_hir::PrimitiveCastOp::ParseFloat) {
                    self.add(Need::ParseNumber);
                }
            }
            Rvalue::StringNormalize { .. } => {
                self.add(Need::DepUnicodeNormalization);
            }
            Rvalue::NumberToLocaleString { .. } => {
                self.add(Need::NumberLocale);
            }
            Rvalue::StructuredClone {
                typed, can_throw, ..
            } => {
                self.add(if *typed {
                    Need::StructuredCloneTyped
                } else {
                    Need::StructuredClone
                });
                if *can_throw {
                    self.add(Need::StructuredCloneThrows);
                }
            }
            Rvalue::StringLocaleCompare { .. } => {
                self.add(Need::LocaleCompare);
            }
            Rvalue::StringSearch { op, .. } => {
                if matches!(op, smelt_hir::StringSearchOp::Regex) {
                    self.add(Need::DepRegress);
                }
            }
            Rvalue::RegexIsMatch { .. }
            | Rvalue::RegexReplace { .. }
            | Rvalue::RegexSplit { .. }
            | Rvalue::RegexFind { .. } => {
                self.add(Need::DepRegress);
            }
            Rvalue::StringRepeat { count_checked, .. } => {
                if *count_checked {
                    self.add(Need::StringRepeatChecked);
                }
            }
            Rvalue::NumericFormat { digits_checked, .. } => {
                self.add(Need::NumberMethods);
                if *digits_checked {
                    self.add(Need::NumberFormatChecked);
                }
            }
            Rvalue::StringNormalizeTo { .. } => {
                self.add(Need::StringNormalizeTo);
            }
            Rvalue::ListResize {
                length_checked: true,
                ..
            }
            | Rvalue::ListFromLength {
                length_checked: true,
                ..
            }
            | Rvalue::ListWithCapacity {
                capacity_checked: true,
                ..
            }
            | Rvalue::ArrayLength { .. } => {
                self.add(Need::ListLength);
            }
            Rvalue::GlobalPattern { .. } => {
                self.add(Need::GlobalRegexp);
            }
            Rvalue::StringReplace { replacement, .. } => {
                // Only a `$` starts a replacement pattern.
                if !matches!(replacement, Operand::Const(Constant::String(text)) if !text.contains('$'))
                {
                    self.add(Need::JsSubstitution);
                }
            }
            Rvalue::ErasedPatternCall { .. } => {
                self.add(Need::ErasedPatternCall);
            }
            Rvalue::RegexExec { .. } => {
                self.add(Need::DepRegress);
            }
            Rvalue::RegexTest { .. } => {
                self.add(Need::DepRegress);
            }
            Rvalue::RegexMatchAll { .. } => {
                self.add(Need::DepRegress);
            }
            Rvalue::HeadersNew { .. } => {
                self.add(Need::Headers);
            }
            Rvalue::UrlSearchParamsNew { .. } => {
                self.add(Need::UrlSearchParams);
                self.add(Need::DepUrl);
            }
            Rvalue::TextEncoderNew => {
                self.add(Need::TextEncoder);
            }
            Rvalue::TextDecoderNew { .. } => {
                self.add(Need::TextDecoder);
            }
            Rvalue::TextEncoderOp { .. } => {
                self.add(Need::TextEncoder);
            }
            Rvalue::TextDecoderOp { .. } => {
                self.add(Need::TextDecoder);
            }
            Rvalue::GlobalObject => {
                self.add(Need::GlobalObject);
            }
            Rvalue::TypedArrayNew { checked, .. } => {
                self.add(Need::ByteArray);
                if *checked {
                    self.add(Need::TypedArrayViewChecked);
                }
            }
            Rvalue::ByteArrayOp { .. } => {
                self.add(Need::ByteArray);
            }
            Rvalue::UrlSearchParamsOp { .. } => {
                self.add(Need::UrlSearchParams);
                self.add(Need::DepUrl);
            }
            Rvalue::AbortOp { op, .. } => {
                self.add(Need::Abort);
                if matches!(op, smelt_hir::AbortOp::Timeout) {
                    self.add(Need::Timers);
                }
            }
            Rvalue::CryptoOp { op, .. } => {
                if matches!(op, smelt_hir::CryptoOp::GetRandomValues) {
                    self.add(Need::CryptoRandomValues);
                }
                if matches!(op, smelt_hir::CryptoOp::Digest) {
                    self.add(Need::CryptoDigest);
                }
                if matches!(op, smelt_hir::CryptoOp::ImportKey | smelt_hir::CryptoOp::Sign | smelt_hir::CryptoOp::Verify) {
                    self.add(Need::CryptoKey);
                }
                if matches!(op, smelt_hir::CryptoOp::RandomUuid) {
                    self.add(Need::DepUuid);
                }
            }
            Rvalue::ErrorNew { .. } => {
                self.add(Need::Error);
            }
            Rvalue::FormDataNew => {
                self.add(Need::FormData);
            }
            Rvalue::FormDataOp { .. } => {
                self.add(Need::FormData);
            }
            Rvalue::ResponseNew { .. } => {
                self.add(Need::Response);
            }
            Rvalue::EventEmitterNew => {
                self.add(Need::EventEmitter);
            }
            Rvalue::EventEmitterOp { .. } => {
                self.add(Need::EventEmitter);
            }
            Rvalue::HttpCreateServer { .. } => {
                self.add(Need::HttpServer);
            }
            Rvalue::SqliteOpen { .. } => {
                self.add(Need::Sqlite);
            }
            Rvalue::SqliteOp { .. } => {
                self.add(Need::Sqlite);
            }
            Rvalue::HttpCreateFetchServer { .. } => {
                self.add(Need::FetchServer);
            }
            Rvalue::HttpServerOp { .. } => {
                self.add(Need::HttpServer);
            }
            Rvalue::IncomingMessageOp { .. } => {
                self.add(Need::HttpServer);
            }
            Rvalue::ServerResponseOp { .. } => {
                self.add(Need::HttpServer);
            }
            Rvalue::RequestNew { .. } => {
                self.add(Need::Request);
                self.add(Need::DepUrl);
            }
            Rvalue::RequestOp { op, .. } => {
                self.add(Need::Request);
                if matches!(op, smelt_hir::RequestOp::FormData) {
                    self.add(Need::FormData);
                }
                if matches!(op, smelt_hir::RequestOp::Json) {
                    self.add(Need::JsonParse);
                }
            }
            Rvalue::ResponseOp { op, .. } => {
                self.add(Need::Response);
                if matches!(op, smelt_hir::ResponseOp::FormData) {
                    self.add(Need::FormData);
                }
                if matches!(op, smelt_hir::ResponseOp::Json) {
                    self.add(Need::JsonParse);
                }
            }
            Rvalue::HeadersOp { .. } => {
                self.add(Need::Headers);
            }
            Rvalue::ConcatSpread { .. } => {
                self.add(Need::ConcatSpread);
            }
            Rvalue::ListRandomChoice { .. } => {
                self.add(Need::DepRand);
            }
            Rvalue::DictPop { default, .. } => {
                if default.is_none() {
                    self.add(Need::PythonDictRead);
                }
            }
            Rvalue::SetRemove {
                op: smelt_hir::SetRemoveOp::Remove,
                ..
            }
            | Rvalue::DictPopItem { .. } => {
                self.add(Need::PythonDictRead);
            }
            Rvalue::ListPop { raises_when_empty: true, .. } => {
                self.add(Need::PyException);
                self.add(Need::SmeltList);
            }
            Rvalue::StringSplit { .. } => {
                self.add(Need::TextSplit);
            }
            Rvalue::JsonStringify { replacer, .. } => {
                self.add(Need::Unknown);
                self.add(Need::DepSerdeJson);
                if replacer.is_none() {
                    self.add(Need::JsonTyped);
                }
            }
            Rvalue::JsonIndent { .. } => {
                self.add(Need::JsonIndent);
                self.add(Need::DepChrono);
            }
            Rvalue::HttpGetText { .. } => {
                self.add(Need::DepReqwest);
            }
            Rvalue::DateNow => {
                self.add(Need::DateNow);
                self.add(Need::DepChrono);
            }
            Rvalue::DateSetNow { .. } => {
                self.add(Need::DateNow);
                self.add(Need::DepChrono);
            }
            Rvalue::DateResetNow => {
                self.add(Need::DateNow);
                self.add(Need::DepChrono);
            }
            Rvalue::DateTimezoneOffset { .. } => {
                self.add(Need::DateTimezoneOffset);
                self.add(Need::DateLocalTime);
            }
            Rvalue::DateSetTimezoneOffset { .. } => {
                self.add(Need::DateTimezoneOffset);
            }
            Rvalue::DateResetTimezoneOffset => {
                self.add(Need::DateTimezoneOffset);
            }
            Rvalue::VitestMockFn { .. } => {
                self.add(Need::VitestMock);
            }
            Rvalue::VitestMockCalledTimes { .. } => {
                self.add(Need::VitestMock);
            }
            Rvalue::VitestMockCalledWith { .. } => {
                self.add(Need::VitestMock);
            }
            Rvalue::VitestRestoreAllMocks => {
                self.add(Need::VitestMock);
            }
            Rvalue::VitestSpyOn { .. } => {
                self.add(Need::VitestMock);
            }
            Rvalue::VitestAsymmetricEqual { .. } => {
                self.add(Need::VitestMock);
            }
            Rvalue::VitestMockLastResolvedWith { .. } => {
                self.add(Need::VitestMock);
            }
            Rvalue::DateTimezoneContext { .. } => {
                self.add(Need::DateTimezoneContext);
            }
            Rvalue::DateToIsoString { .. } => {
                self.add(Need::DepChrono);
            }
            Rvalue::DateToString { .. } => {
                self.add(Need::DepChrono);
                self.add(Need::DateLocalString);
            }
            Rvalue::DateToUtcString { .. } => {
                self.add(Need::DepChrono);
            }
            // A string read without an offset is local time.
            Rvalue::DateFromValue { .. } => {
                self.add(Need::DepChrono);
                self.add(Need::DateLocalTime);
            }
            Rvalue::DateFromParts { zone, .. }
            | Rvalue::DateGetPart { zone, .. }
            | Rvalue::DateSetPart { zone, .. } => {
                self.add(Need::DepChrono);
                if *zone == smelt_hir::DateZone::Local {
                    self.add(Need::DateLocalTime);
                }
            }
            Rvalue::DateSetTime { .. } => self.add(Need::DepChrono),
            // The map or set it marks carries its own needs.
            Rvalue::WeakCollection { .. } => {}
            Rvalue::ObjectIntegritySet { .. }
            | Rvalue::ObjectIntegrityTest { .. }
            | Rvalue::ObjectIntegrityGuard { .. } => self.add(Need::ObjectIntegrity),
            Rvalue::UrlField { .. } => {
                self.add(Need::DepUrl);
            }
            Rvalue::BlobFromParts { .. } => {
                self.add(Need::Blob);
            }
            Rvalue::BlobOp { .. } => {
                self.add(Need::Blob);
            }
            Rvalue::UnmodeledImport => {
                self.add(Need::Unknown);
            }
            Rvalue::TestRuntimeCheck { .. } => {
                self.add(Need::VitestMock);
            }
            Rvalue::FastCheckNamespace | Rvalue::FastCheckRun { .. } => {
                self.add(Need::FastCheck);
            }
            Rvalue::HostGlobalRead { .. } => {
                self.add(Need::HostOverride);
            }
            Rvalue::HostGlobalWrite { .. } => {
                self.add(Need::HostOverride);
            }
            Rvalue::HostGlobalPresent { .. } => {
                self.add(Need::HostOverride);
            }
            Rvalue::ClassValue { .. }
            | Rvalue::StaticDispatch {
                member: smelt_hir::StaticMember::ClassValue,
                ..
            } => {
                self.add(Need::ClassValue);
            }
            Rvalue::StaticDispatch { .. } => {}
            // A `matches!` over the generated union enum: no runtime helper.
            Rvalue::UnionArmTest { .. } => {}
            Rvalue::InstanceOfValue { .. } => {
                self.add(Need::InstanceOfValue);
            }
            // IsLooselyEqual over erased values (`smelt_js_loose_eq`) needs the
            // carrier; over typed primitive operands it needs none. Which one
            // depends on the operand types, decided where the body's locals
            // are known (`RuntimeDemand::scan_loose_equality`).
            Rvalue::Binary { op: smelt_hir::BinOp::JsLooseEq | smelt_hir::BinOp::JsLooseNotEq, .. } => {}
            Rvalue::UnknownIs { .. } => {
                self.add(Need::Unknown);
            }
            Rvalue::TypeofValue { .. } => {
                self.add(Need::Typeof);
            }
            // A collection or array iterator is a generator (`smelt_live_iterator`).
            Rvalue::CollectionIterator { checked, .. } => {
                self.add(Need::IteratorResult);
                if *checked {
                    self.add(Need::PyWalk);
                }
            }
            Rvalue::ListIterator { .. } => {
                self.add(Need::IteratorResult);
            }
            // A step that raises when the walked `dict` or `set` changed size.
            Rvalue::CheckedCollectionNext { .. } => {
                self.add(Need::PyWalk);
            }
            Rvalue::CollectionNext { unwritten, .. } => {
                if *unwritten {
                    self.add(Need::SlotWalk);
                }
            }
            Rvalue::DefineProperties { .. } | Rvalue::ReflectDefine { .. } => {
                self.add(Need::DefineProperties);
            }
            Rvalue::PropertyDescriptor { key, .. } => {
                self.add(Need::PropertyDescriptor);
                if key.is_none() {
                    self.add(Need::OwnNames);
                }
            }
            Rvalue::ReflectGet { .. } => {
                self.add(Need::ReflectGet);
            }
            Rvalue::ReflectSet { .. } => {
                self.add(Need::ReflectSet);
            }
            Rvalue::SetPrototypeOf { .. } => {
                self.add(Need::SetPrototypeOf);
            }
            Rvalue::PresentValue { message, .. } => {
                self.add(Need::AbsentRead);
                if message.searched.is_some() {
                    self.add(Need::OwnNames);
                }
            }
            Rvalue::DictEntryPush {
                absent: Some(_), ..
            } => {
                self.add(Need::AbsentRead);
            }
            Rvalue::ErasedIterate { .. } => {
                self.add(Need::Unknown);
                self.add(Need::Generator);
            }
            // Asked where the types are known (`scan_statement`).
            Rvalue::UnknownCast { .. } => {}
            Rvalue::ErasedIterableTake { .. }
            | Rvalue::ErasedArrayLike { .. } => {
                self.add(Need::Unknown);
            }
            Rvalue::AsyncOp { op, .. } => {
                self.add(Need::DepTokio);
                if matches!(
                    op,
                    smelt_hir::AsyncOp::ImportModule(_) | smelt_hir::AsyncOp::EvaluateModule(_)
                ) {
                    self.add(Need::ModuleState);
                }
                if matches!(op, smelt_hir::AsyncOp::AllSettled) {
                    self.add(Need::AllSettled);
                }
                if matches!(op, smelt_hir::AsyncOp::Any) {
                    self.add(Need::PromiseAny);
                }
                if matches!(op, smelt_hir::AsyncOp::HttpFetch) {
                    self.add(Need::Response);
                }
                if matches!(op, smelt_hir::AsyncOp::HttpFetch | smelt_hir::AsyncOp::HttpGetText) {
                    self.add(Need::DepReqwest);
                    // An idle event loop waits for the response (`SmeltIoGuard`).
                    self.add(Need::Timers);
                }
                if op.is_python() {
                    self.add(Need::PyTask);
                }
                if op.arms_a_timer() {
                    self.add(Need::Timers);
                }
            }
            Rvalue::UriTranscode { .. } => {
                self.add(Need::UriEncode);
                self.add(Need::UriDecode);
            }
            Rvalue::ConsoleValue => self.add(Need::ConsoleObject),
            Rvalue::ProcessStream { .. } => self.add(Need::ProcessStream),
            Rvalue::ProcessEnv => self.add(Need::ProcessEnv),
            Rvalue::StreamWrite { .. } => self.add(Need::StreamWrite),
            Rvalue::PyWrite { .. } => self.add(Need::PyPrint),
            Rvalue::HostModuleCall { op, .. } => {
                if matches!(op, smelt_hir::HostModuleOp::Path(_)) {
                    self.add(Need::NodePath);
                }
                if matches!(op, smelt_hir::HostModuleOp::Hash(_)) {
                    self.add(Need::NodeHash);
                }
            }
            Rvalue::UrlOp { op, .. } => {
                if !matches!(op, smelt_hir::UrlOp::Set(smelt_hir::UrlField::Href)) {
                    self.add(Need::Url);
                }
                if matches!(op, smelt_hir::UrlOp::Set(smelt_hir::UrlField::Href)) {
                    self.add(Need::UrlThrowing);
                }
            }
            Rvalue::PythonDivision { .. } => {
                self.add(Need::PythonDivision);
            }
            Rvalue::PythonDictRead { .. } => {
                self.add(Need::PythonDictRead);
            }
            Rvalue::PyValueRead { .. } | Rvalue::PyValueInstance { .. } => {
                self.add(Need::PyValue);
            }
            Rvalue::PyValueTypeName { qualified, .. } => {
                self.add(Need::PyValue);
                if *qualified {
                    self.add(Need::PyQualifiedName);
                }
            }
            Rvalue::PyValueCall { op, .. } => {
                use smelt_hir::{PyArithmeticOp as Op, PyValueOp};
                self.add(Need::PyValueOps);
                // `text % values` formats them.
                if matches!(
                    op,
                    PyValueOp::Arithmetic(Op::Mod) | PyValueOp::InPlace(Op::Mod)
                ) {
                    self.add(Need::PyPercent);
                }
                // `s |= t` is the method of the set or the dictionary.
                if matches!(op, PyValueOp::InPlace(Op::And | Op::Or | Op::Xor)) {
                    self.add(Need::PyValueMethods);
                }
                // `d | e` is a new dictionary of any keys and values.
                if matches!(op, PyValueOp::Arithmetic(Op::Or)) {
                    self.add(Need::JsKeyed);
                }
            }
            Rvalue::PyValueMeasured { measure, .. } => {
                self.add(Need::PyValueOps);
                if *measure == PyValueMeasure::Index {
                    self.add(Need::PyValueMethods);
                }
            }
            Rvalue::PyValueMethod { method, names, .. } => {
                self.add(Need::PyValueMethods);
                // A function knows its parameters by its description.
                if method == "__call__" && !names.is_empty() {
                    self.add(Need::PyHeldCall);
                }
                if method == "__format__" {
                    self.add(Need::PyFormat);
                }
                if method == "casefold" {
                    self.add(Need::PyCaseFold);
                }
            }
            Rvalue::PyValueContains { .. } => self.add(Need::PyValueMethods),
            Rvalue::PyValueIterate { .. } => {
                self.add(Need::PyValueMethods);
                self.add(Need::IteratorResult);
            }
            Rvalue::PySorted { .. } => {
                self.add(Need::PyValueOps);
                self.add(Need::PySort);
            }
            Rvalue::PyListSort { .. } => {
                self.add(Need::PyValueOps);
                self.add(Need::PyListSort);
                self.add(Need::PySort);
                self.add(Need::SmeltList);
            }
            Rvalue::PyExtremum { .. } => {
                self.add(Need::PyValueOps);
                self.add(Need::PyException);
            }
            Rvalue::BindingCheck { unbound, .. } => {
                self.add(Need::Binding);
                match unbound {
                    smelt_hir::UnboundRead::JsTemporalDeadZone => self.add(Need::BindingTdz),
                    smelt_hir::UnboundRead::PyLocal
                    | smelt_hir::UnboundRead::PyFreeVariable
                    | smelt_hir::UnboundRead::PyGlobal => self.add(Need::BindingPy),
                }
            }
            Rvalue::ClaimedRead { .. } => self.add(Need::ClaimedRead),
            Rvalue::ListCheck { .. } => {
                self.add(Need::ListCheck);
            }
            // Its receiver is erased, which the receiver's type asks for.
            Rvalue::PropertyWriteCheck { .. } => {}
            // What keeps the other value is asked for by the stray plan.
            Rvalue::PropertyReadCheck { .. } => {}
            Rvalue::PropertyKept { .. } | Rvalue::PropertyReadAt { .. } => self.add(Need::Strays),
            Rvalue::MethodCheck { .. } => self.add(Need::MethodCheck),
            Rvalue::PythonListRead { .. } => {
                self.add(Need::PythonListRead);
            }
            Rvalue::PythonUnpack { .. } => self.add(Need::PythonUnpack),
            Rvalue::PyValueUnpack { .. } => {
                self.add(Need::PyValueMethods);
                self.add(Need::PythonUnpack);
                self.add(Need::IteratorResult);
            }
            Rvalue::PyExceptionNew { .. } => {
                self.add(Need::PyException);
            }
            Rvalue::PyCallBinding { step, .. } => {
                if matches!(step, smelt_hir::PyCallStep::Method { .. }) {
                    self.add(Need::PyValueMethods);
                }
                self.add(match step {
                    smelt_hir::PyCallStep::Keywords { .. }
                    | smelt_hir::PyCallStep::Arguments(_) => Need::PyCallBinding,
                    smelt_hir::PyCallStep::Describe { .. }
                    | smelt_hir::PyCallStep::Held
                    | smelt_hir::PyCallStep::Method { .. } => Need::PyHeldCall,
                });
            }
            // The container's own type pulls its block in (`add_stdlib_class`);
            // an op on one is listed so the dispatch stays exhaustive.
            Rvalue::PyCollectionNew { .. } | Rvalue::PyCollectionOp { .. } => {}
            Rvalue::PyBytesLiteral { .. } => {
                self.add_stdlib_class(smelt_stdlib::StdlibClass::PyLibrary(
                    smelt_stdlib::PyLibraryClass::Bytes,
                ));
            }
            Rvalue::PyLibraryCall { function, .. } => {
                let row = function.row();
                let owner = row.rust.split("::").next().unwrap_or_default();
                if row.name.starts_with("sys.std") {
                    self.add(Need::PyStandardFiles);
                }
                if row.name.starts_with("subprocess.") {
                    self.add(Need::PyProcess);
                }
                match smelt_stdlib::PY_LIBRARY_CLASSES.iter().find(|class| class.rust == owner) {
                    Some(class) => self.add_stdlib_class(smelt_stdlib::StdlibClass::PyLibrary(class.class)),
                    None if owner == "SmeltPyOs" => self.add(Need::PySystem),
                    None if owner == "SmeltPyShutil" => self.add(Need::PyShutil),
                    None => self.add(Need::PyOsError),
                }
            }
            Rvalue::PyStr { .. } => {
                self.add(Need::PyRepr);
            }
            Rvalue::PyRepr { .. } => {
                self.add(Need::PyRepr);
            }
            Rvalue::PyJsonDumps {
                options, refusable, ..
            } => {
                self.add(Need::PyJsonDumps);
                if !options.is_empty() {
                    self.add(Need::PyJsonOptions);
                }
                // A key of no static type is asked how it compares.
                if options.contains(&PyJsonOption::SortKeys) && *refusable {
                    self.add(Need::PyValueOps);
                }
                if options.contains(&PyJsonOption::Default) {
                    self.add(Need::PyJsonDefault);
                }
                self.add(Need::PyRepr);
            }
            Rvalue::PyJsonLoads { .. } => {
                self.add(Need::PyJsonLoads);
            }
            Rvalue::PyExceptionArgs { .. } | Rvalue::PyExceptionValue { .. } => {
                self.add(Need::PyException);
            }
            Rvalue::PyExceptionContext { .. } | Rvalue::PyExceptionHandling { .. } => {
                self.add(Need::PyExceptionContext);
            }
            Rvalue::PyExceptionClassOf { .. }
            | Rvalue::PyExceptionClassNew { .. }
            | Rvalue::PyExceptionClassBelow { .. }
            | Rvalue::PyExceptionClassName { .. }
            | Rvalue::PyExceptionTraceback { .. } => {
                self.add(Need::PyExceptionClass);
            }
            Rvalue::PyExceptionTypeName { qualified, .. } => {
                self.add(Need::PyException);
                if *qualified {
                    self.add(Need::PyQualifiedName);
                }
            }
            Rvalue::PyExceptionCaughtBy { .. }
            | Rvalue::PyExceptionArgsNew { .. }
            | Rvalue::PyExceptionFromInstance { .. }
            | Rvalue::PyExceptionInstance { .. }
            | Rvalue::PyExceptionDefaultText { .. } => {
                self.add(Need::PyException);
            }
            Rvalue::PythonSequenceRead { .. } => {
                self.add(Need::PyException);
                self.add(Need::PyStrPositions);
            }
            Rvalue::PyStrSlice { .. } => {
                self.add(Need::PyStrPositions);
            }
            Rvalue::PythonStepSlice { .. }
            | Rvalue::PythonSliceDelete { .. }
            | Rvalue::PythonSliceAssign { .. }
            | Rvalue::PythonListExtrema { .. }
            | Rvalue::ListIndex { .. }
            | Rvalue::ListRemove { .. } => {
                self.add(Need::PyException);
            }
            Rvalue::RemovalCount { .. } => {
                self.add(Need::Removals);
            }
            Rvalue::Base64Transcode { .. } => {
                self.add(Need::Base64);
            }
            Rvalue::RegExpCompile { .. } => {
                self.add(Need::RegExpCompile);
            }
            Rvalue::DataViewAccess { .. } => {
                self.add(Need::DataViewAccess);
            }
            Rvalue::BoxPrimitive { .. } => self.add(Need::BoxedPrimitives),
            Rvalue::BigIntCall { op, .. } => {
                if matches!(op, smelt_hir::BigIntOp::JsonStringify) {
                    self.add(Need::DepSerdeJson);
                }
            }
            Rvalue::UrlNew { .. } => {
                self.add(Need::UrlThrowing);
            }
            Rvalue::PyNumericCall { op, .. } => {
                self.add(Need::PyInt);
                if matches!(op, smelt_hir::PyNumericOp::Chr | smelt_hir::PyNumericOp::Ord) {
                    self.add(Need::PyStrMethods);
                }
                if matches!(
                    op,
                    smelt_hir::PyNumericOp::HashInt
                        | smelt_hir::PyNumericOp::HashFloat
                        | smelt_hir::PyNumericOp::HashText
                        | smelt_hir::PyNumericOp::HashTuple
                ) {
                    self.add(Need::PyHash);
                }
                if matches!(op, smelt_hir::PyNumericOp::HashValue) {
                    self.add(Need::PyHashValue);
                }
            }
            Rvalue::PyStrCall { op, .. } => {
                self.add(Need::PyStrMethods);
                if matches!(op, smelt_hir::PyStrOp::CaseFold) {
                    self.add(Need::PyCaseFold);
                }
            }
            Rvalue::PyFormat { .. } | Rvalue::PyFormatDynamic { .. } => {
                self.add(Need::PyFormat);
            }
            Rvalue::PyListStoreAt { .. } => {
                self.add(Need::PyListStore);
            }
            Rvalue::PyListPopAt { .. } | Rvalue::PyListDeleteAt { .. } => {
                self.add(Need::PyException);
            }
            Rvalue::JsonParse { .. } => {
                self.add(Need::JsonParse);
                self.add(Need::ErasedAnswer);
            }
            // A step of anything but a built-in iterator can throw.
            Rvalue::GeneratorNext { builtin: false, .. }
            | Rvalue::GeneratorCollect { builtin: false, .. }
            | Rvalue::GeneratorTake { builtin: false, .. }
            | Rvalue::GeneratorFromProtocol { .. } => {
                self.add(Need::Generator);
            }
            Rvalue::GeneratorNext { builtin: true, .. }
            | Rvalue::GeneratorCollect { builtin: true, .. }
            | Rvalue::GeneratorTake { builtin: true, .. }
            | Rvalue::GeneratorDone { .. }
            | Rvalue::GeneratorStarted { .. }
            | Rvalue::GeneratorValue { .. }
            | Rvalue::GeneratorYielded { .. }
            | Rvalue::GeneratorCompleted { .. }
            | Rvalue::ClosureCallSpread { .. }
            // See `EmitContext::a_bound_read_is_erased`.
            | Rvalue::BoundMethod { .. }
            | Rvalue::BoundField { .. }
            | Rvalue::BoundValue { .. }
            | Rvalue::ClosureCallRest { .. }
            | Rvalue::OptionalField { .. }
            | Rvalue::OptionalIndex { .. }
            | Rvalue::Len { .. }
            | Rvalue::FunctionNamedAs { .. }
            | Rvalue::IsEmpty { .. }
            | Rvalue::NumericAbs { .. }
            | Rvalue::NumericHypot { .. }
            | Rvalue::NumericPredicate { .. }
            | Rvalue::NumericUnaryFunc { .. }
            | Rvalue::NumericPow { .. }
            | Rvalue::NumericAtan2 { .. }
            | Rvalue::NumericToStringRadix { .. }
            // By its pattern's type: `RuntimeDemand::scan_value`.
            | Rvalue::RegexReplaceCallback { .. }
            | Rvalue::StringCase { .. }
            | Rvalue::StringIsWellFormed { .. }
            | Rvalue::StringToWellFormed { .. }
            | Rvalue::ObjectToStringTag { .. }
            // The operand's `Symbol` type already demands `Need::Symbol`.
            | Rvalue::SymbolDescription { .. }
            | Rvalue::SymbolUnique { .. }
            | Rvalue::SymbolDescribed { .. }
            | Rvalue::SymbolKeyFor { .. }
            // The `Symbol` type of its destination demands `Need::Symbol`.
            | Rvalue::SymbolFor { .. }
            | Rvalue::StringTrim { .. }
            | Rvalue::StringAffix { .. }
            | Rvalue::StringRemoveAffix { .. }
            | Rvalue::StringFromCodes { .. }
            | Rvalue::StringPad { .. }
            | Rvalue::StringPredicate { .. }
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
            | Rvalue::ProcessEnvRead { .. }
            | Rvalue::ProcessArgv
            | Rvalue::ListConcat { .. }
            | Rvalue::ListRepeat { .. }
            | Rvalue::ListSearch { .. }
            | Rvalue::ListCallback { .. }
            | Rvalue::ListFromLength { .. }
            | Rvalue::ListWithCapacity { .. }
            | Rvalue::ListFromLengthMap { .. }
            | Rvalue::ListReduce { .. }
            | Rvalue::ListSlice { .. }
            | Rvalue::ListSplice { .. }
            | Rvalue::ListResize { .. }
            | Rvalue::ListVacate { .. }
            | Rvalue::ListFill { .. }
            | Rvalue::ListCopyWithin { .. }
            | Rvalue::ListWith { .. }
            | Rvalue::ListFlat { .. }
            | Rvalue::ListProjection { .. }
            | Rvalue::ListCopy { .. }
            | Rvalue::ListCount { .. }
            | Rvalue::ListSum { .. }
            | Rvalue::ListBoolFold { .. }
            | Rvalue::ListSorted { .. }
            | Rvalue::ListReversed { .. }
            | Rvalue::ListEnumerate { .. }
            | Rvalue::ListZip { .. }
            | Rvalue::ListRange { .. }
            | Rvalue::TupleContains { .. }
            | Rvalue::DictContainsKey { .. }
            | Rvalue::EnumeratedKeyKept { .. }
            | Rvalue::DictSet { .. }
            | Rvalue::DictRemoveKey { .. }
            | Rvalue::DictGet { .. }
            | Rvalue::DictSetDefault { .. }
            | Rvalue::DictClear { .. }
            | Rvalue::DictUpdate { .. }
            | Rvalue::DictAssign { .. }
            | Rvalue::CallableObjectAssign { .. }
            | Rvalue::DictCopy { .. }
            | Rvalue::RecordSpread { .. }
            | Rvalue::DictProjection { .. }
            | Rvalue::WalkGoesOn { .. }
            | Rvalue::CollectionAt { .. }
            | Rvalue::StringChars { .. }
            | Rvalue::PyStrByteLen { .. }
            | Rvalue::PyStrCharAt { .. }
            | Rvalue::StringJoin { .. }
            | Rvalue::HostConstruct { .. }
            | Rvalue::BuiltinNamespace { .. }
            | Rvalue::ArgumentsObject { .. }
            | Rvalue::FunctionTableLookup { .. }
            | Rvalue::InstanceOf { .. }
            | Rvalue::PrototypeSentinel { .. }
            | Rvalue::ObjectFromPrototype { .. }
            | Rvalue::ListToSet { .. }
            | Rvalue::ListPairsToDict { .. }
            | Rvalue::TupleToList { .. }
            | Rvalue::ListToTuple { .. }
            | Rvalue::TupleToSet { .. }
            | Rvalue::TupleIndex { .. }
            | Rvalue::TupleSlice { .. }
            | Rvalue::ClosureCall { .. }
            | Rvalue::OptionalMethod { .. }
            | Rvalue::OptionalCoalesce { .. }
            | Rvalue::OptionalDefault { .. }
            | Rvalue::ListPush { .. }
            | Rvalue::ListExtend { .. }
            | Rvalue::ListInsert { .. }
            | Rvalue::ListUnshift { .. }
            | Rvalue::ListReverse { .. }
            | Rvalue::ListClear { .. }
            | Rvalue::ListSort { .. }
            | Rvalue::ListPop { .. }
            | Rvalue::ListShift { .. }
            | Rvalue::Use(..)
            | Rvalue::StoreBack(..)
            | Rvalue::DictEntryPush { .. }
            | Rvalue::GeneratorYield { .. }
            | Rvalue::List(..)
            | Rvalue::Set(..)
            | Rvalue::Dict(..)
            | Rvalue::Tuple(..)
            | Rvalue::Binary { .. }
            | Rvalue::Unary { .. }
            | Rvalue::UnionMethod { .. }
            | Rvalue::Struct { .. }
            | Rvalue::ExternalClassInstance { .. }
            | Rvalue::Closure { .. }
            | Rvalue::GlobalGet { .. }
            | Rvalue::GlobalSet { .. }
            | Rvalue::GlobalTextPush { .. }
            | Rvalue::Await(..)
            | Rvalue::MethodPlaceholder
            // Its needs follow from the type of its value (`scan_value`).
            | Rvalue::ConsoleText { .. }
            | Rvalue::AccessorFunction { .. }
            | Rvalue::AccessorSet { .. } => {}
            Rvalue::KeyedAccessorSet { .. } => self.add(Need::GuardedWrite),
        }
    }
}
