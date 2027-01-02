//! Expression and literal representation for HIR.

mod call;
mod control_flow;
mod core;
mod date_format;
/// Split expression kind variants.
mod kinds;
mod literals;
/// Structural child-expression remapping over `ExprKind`.
mod map;
mod ops;
/// The checks of a Python call bound at run time.
mod py_call_binding;
mod py_collection_ops;
mod types;

/// `dump` spellings of the operation selectors.
mod op_text;

pub use call::{CaptureMode, ClosureCapture, ClosureExpr, ClosureThis, FunctionLength, Param};
pub use control_flow::AsyncOp;
pub use core::Expr;
pub use date_format::{
    DATE_FORMAT_RESOLVED, DateFormatCall, DateFormatOp, DateFormatOption, DateFormatOptionKind,
};
pub use kinds::{ExprKind, GeneratorResumeKind, ListSpliceItem, PropertyLookup, StaticMember};
pub use literals::{Literal, UnknownKind};
pub use ops::{
    AbortOp, AccessorHalf, Base64Op, BigIntOp, BlobOp, BoolFoldOp, ByteArrayOp, ConsoleDirective,
    CryptoOp, DatePart, DateStringStyle, DateZone, DictProjectionOp, ErasedPatternMethod,
    EventEmitterOp, FormDataOp, GlobalPatternMethod, HashOp, HeadersOp, HostModuleOp, HttpServerOp,
    IncomingMessageOp, IntegrityOp, ListCallbackOp, ListProjectionOp, ListSearchOp, ListWalk,
    NumericExtremaOp, NumericFormatMethod, NumericPredicateOp, NumericRoundOp, NumericUnaryFuncOp,
    PathOp, PrimitiveCastOp, PropertyChange, PyArithmeticOp, PyHandlingStep, PyInstanceTarget,
    PyMemoCache, PyNumericOp, PyStrOp, PyValueMeasure, PyValueOp, PythonDivisionOp, RecordMerge,
    RegexReplaceArg, RequestInitMember, RequestOp, ResponseOp, ServerResponseOp, SetBinaryOp,
    SetProjectionOp, SetRelationOp, SetRemoveOp, SqliteOp, StringAffixOp, StringCaseOp,
    StringNormalizeForm, StringPadOp, StringPredicateOp, StringReplaceOp, StringSearchOp,
    StringSliceKind, StringTrimSide, TextCodeKind, TextDecoderOp, TextEncoderOp, UnboundRead,
    UriTranscodeOp, UrlField, UrlOp, UrlSearchParamsOp, regex_replace_args_text,
};
pub use py_call_binding::{PyCallShape, PyCallStep};
pub use py_collection_ops::{PyCollectionCtor, PyCollectionMethod};
pub use types::{BinOp, UnaryOp, bin_op_text};
