//! Operator enums for lowered expression intrinsics.

use serde::{Deserialize, Serialize};

/// A directly lowered string case conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringCaseOp {
    /// Convert a string to lower case.
    Lower,
    /// Convert a string to upper case.
    Upper,
}

/// A directly lowered Unicode string normalization form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringNormalizeForm {
    /// Canonical decomposition followed by canonical composition.
    Nfc,
    /// Canonical decomposition.
    Nfd,
    /// Compatibility decomposition followed by canonical composition.
    Nfkc,
    /// Compatibility decomposition.
    Nfkd,
}

/// A directly lowered numeric rounding operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumericRoundOp {
    /// Round toward negative infinity.
    Floor,
    /// Round toward positive infinity.
    Ceil,
    /// Round to the nearest integer value.
    Round,
    /// Round toward zero.
    Trunc,
}

/// A directly lowered numeric extrema operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumericExtremaOp {
    /// Compute the smallest argument.
    Min,
    /// Compute the largest argument.
    Max,
}

/// A directly lowered boolean collection fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoolFoldOp {
    /// Return true when every item is true.
    All,
    /// Return true when at least one item is true.
    Any,
}

/// A directly lowered unary numeric function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumericUnaryFuncOp {
    /// Square root.
    Sqrt,
    /// Cube root.
    Cbrt,
    /// Numeric sign.
    Sign,
    /// Sine.
    Sin,
    /// Cosine.
    Cos,
    /// Tangent.
    Tan,
    /// Arcsine.
    Asin,
    /// Arccosine.
    Acos,
    /// Arctangent.
    Atan,
    /// Natural logarithm.
    Log,
    /// Base-10 logarithm.
    Log10,
    /// Base-2 logarithm.
    Log2,
    /// Exponential function.
    Exp,
    /// `Math.clz32`: the number of leading zero bits of `ToUint32(x)`.
    Clz32,
}

/// A directly lowered primitive conversion operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrimitiveCastOp {
    /// Convert to boolean.
    ToBool,
    /// Convert to integer.
    ToInt,
    /// Convert to floating-point number.
    ToFloat,
    /// Store a `number` the TypeScript frontend PROVED to be a whole number in
    /// `[-2^31, 2^31 - 1]` (and not `-0`) into a Bun `int32` slot
    /// (an `I32` [`crate::Type::FixedInt`], or its optional form). The
    /// conversion is exact for every such value, so it neither wraps nor
    /// checks; the proof is `smelt_frontend_ts`'s `lowering::int32`.
    ToInt32,
    /// Store a Python `bool` in an `int` slot. The value stays that `bool`: it
    /// prints `True` and is an instance of `bool`, where [`Self::ToInt`]
    /// (`int(flag)`) is the number `0` or `1`.
    BoolAtInt,
    /// Store a member of an `IntEnum` in an `int` slot. The value stays that
    /// member: it prints and is an instance as one, and computes as its number.
    MemberAtInt,
    /// A Python `bool` as the operand of `&`, `|` or `^` beside an `int`: the
    /// `bool` where that `int` may hold one, since two `bool`s answer a `bool`,
    /// and its number in a program where none does. Nothing stores it.
    BoolBesideInt,
    /// Parse a JavaScript-coerced string as a floating-point number.
    ParseFloat,
    /// JavaScript's `ToNumber`, which an operand of arithmetic and an argument of
    /// `Math` go through. It throws for a `bigint`.
    ToJsNumber,
    /// `Number(x)`, and the key of a list slot: [`Self::ToJsNumber`], for which a
    /// `bigint` is a number too.
    NumberOfAny,
    /// Convert to string.
    ToString,
    /// JavaScript `ToPrimitive` of an erased value under the `default` hint, as
    /// `+` applies it: an object with a `[Symbol.toPrimitive]`, `valueOf` or
    /// `toString` of its own answers that member's primitive. Any other value
    /// is unchanged. MIR lowering drops it where no object of the program
    /// declares such a member.
    ToPrimitive,
    /// [`Self::ToPrimitive`] under the `number` hint, as `Number(x)`, `x * y`
    /// and `x < y` apply it.
    ToNumericPrimitive,
    /// `String.fromCharCode(...codes)`: the operand is a list of numbers, each
    /// taken through `ToUint16` as one UTF-16 code unit.
    FromCharCodes,
    /// `String.fromCodePoint(...points)`: the operand is a list of numbers,
    /// each one Unicode code point.
    FromCodePoints,
}

impl PrimitiveCastOp {
    /// Whether the cast gives JavaScript's number of a value.
    #[must_use]
    pub const fn gives_js_number(self) -> bool {
        matches!(self, Self::ToJsNumber | Self::NumberOfAny)
    }

    /// Whether the cast only asks an object for its primitive, and leaves every
    /// other value unchanged.
    #[must_use]
    pub const fn converts_objects(self) -> bool {
        matches!(self, Self::ToPrimitive | Self::ToNumericPrimitive)
    }
}

/// A JavaScript `bigint` operation that can THROW a catchable error.
///
/// Every one of these raises a `RangeError` (or, for a malformed string, a
/// `SyntaxError`; for a serialized bigint, a `TypeError`) on some input, and JavaScript lets a `try` catch it. MIR's
/// exception edges live on call terminators, so each lowers to a fallible
/// builtin call rather than an rvalue; see
/// `standards-throwing-rvalue.md` (in git history). The infallible bigint
/// operators (`+ - * & | ^`, comparisons) stay ordinary rvalues.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BigIntOp {
    /// `BigInt(value)`: a number must be an integer (else `RangeError`), a
    /// string must parse as an integer literal (else `SyntaxError`), a boolean
    /// is `0n`/`1n`, and a bigint is returned unchanged.
    From,
    /// `BigInt.asIntN(bits, value)`: `value` wrapped into a signed `bits`-wide
    /// two's-complement range. `bits` outside `[0, 2^53 - 1]` is a `RangeError`.
    AsIntN,
    /// `BigInt.asUintN(bits, value)`: `value` modulo `2^bits`.
    AsUintN,
    /// `a / b`, truncating toward zero; a zero divisor is a `RangeError`.
    Div,
    /// `a % b`, taking the dividend's sign; a zero divisor is a `RangeError`.
    Rem,
    /// `a ** b`; a negative exponent is a `RangeError`.
    Pow,
    /// `a << b`; a result past V8's 2^30-bit cap is a `RangeError`. A
    /// negative count shifts right.
    Shl,
    /// `a >> b`, rounding toward negative infinity. A negative count shifts
    /// left, so it shares `Shl`'s size `RangeError`.
    Shr,
    /// `bigint.toString(radix)`; a radix outside `2..=36` is a `RangeError`.
    /// The only operation here whose result is a `string`, not a `bigint`
    /// (see [`Self::returns_string`]).
    ToStringRadix,
    /// `JSON.stringify(value)` over a value whose type can hold a bigint: a
    /// bigint anywhere in the value is a `TypeError` (`Do not know how to
    /// serialize a BigInt`), since JSON has no bigint spelling. A value whose
    /// type cannot hold one keeps the infallible `JsonStringify` rvalue.
    JsonStringify,
}

impl BigIntOp {
    /// The JavaScript spelling of the operation, for dumps and diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::From => "BigInt",
            Self::AsIntN => "BigInt.asIntN",
            Self::AsUintN => "BigInt.asUintN",
            Self::Div => "bigint_div",
            Self::Rem => "bigint_rem",
            Self::Pow => "bigint_pow",
            Self::Shl => "bigint_shl",
            Self::Shr => "bigint_shr",
            Self::ToStringRadix => "bigint_to_string_radix",
            Self::JsonStringify => "bigint_json_stringify",
        }
    }

    /// Whether the operation answers a `string` rather than a `bigint`.
    #[must_use]
    pub const fn returns_string(self) -> bool {
        matches!(self, Self::ToStringRadix | Self::JsonStringify)
    }
}

/// A Python numeric operation that can RAISE, most of them over an `int`
/// (see [`crate::Type::PyInt`]).
///
/// Each raises a `CPython` exception on some input (`int("x")` is a
/// `ValueError`, `1 // 0` a `ZeroDivisionError`, `float(2**1024)` an
/// `OverflowError`, `xs[2**70]` an `IndexError`), and a `try` can catch it, so
/// MIR carries the op as the callee of a call terminator whose unwind edge
/// reaches the handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyNumericOp {
    /// `int(text)`: `[text]`, `CPython`'s base-10 integer grammar.
    Parse,
    /// `int(text, base)`: `[text, base]`; base 0 reads the base from the
    /// text's prefix.
    ParseBase,
    /// `int(x)` of a `float`: `[x]`, truncated toward zero. `NaN` is a
    /// `ValueError` and an infinity an `OverflowError`.
    FromFloat,
    /// `float(n)`: `[n]`, correctly rounded; past `f64`'s range an
    /// `OverflowError`.
    ToFloat,
    /// `a / b`: `[a, b]`, correctly rounded true division into a `float`.
    TrueDiv,
    /// `a // b`: `[a, b]`, rounded toward negative infinity.
    FloorDiv,
    /// `a % b`: `[a, b]`, taking the divisor's sign.
    Mod,
    /// `a ** b` with an exponent that is not provably negative: `[a, b]`, an
    /// exact `int`.
    Pow,
    /// `a ** b` with a provably negative exponent: `[a, b]`, a `float`.
    PowFloat,
    /// `pow(a, b, m)`: `[a, b, m]`.
    PowMod,
    /// `a << b`: `[a, b]`; a negative count is a `ValueError`.
    Shl,
    /// `a >> b`: `[a, b]`; a negative count is a `ValueError`.
    Shr,
    /// The `int` as a sequence index: `[n]`, an `IndexError` past `i64`.
    ToIndex,
    /// The `int` as a size (a repeat count): `[n]`, an `OverflowError` past
    /// `i64`.
    ToSize,
    /// `round(x)` of a `float`: `[x]`, the nearest `int`, ties to even.
    RoundToInt,
    /// `round(x, ndigits)` of a `float`: `[x, ndigits]`, correctly rounded.
    RoundFloat,
    /// `round(n, ndigits)` of an `int`: `[n, ndigits]`.
    RoundInt,
    /// `chr(code)`: `[code]` (a machine integer); outside the code points a
    /// `ValueError`.
    Chr,
    /// `ord(text)`: `[text]`, a machine integer; not one character a
    /// `TypeError`.
    Ord,
    /// `float(text)`: `[text]`, `CPython`'s float grammar (surrounding
    /// whitespace, `_` between digits, `inf`/`nan`); anything else is a
    /// `ValueError`.
    ParseFloat,
    /// `range(start, stop, step)`: `[start, stop, step]`, the `list[int]` of
    /// its elements; a zero step is a `ValueError`.
    Range,
    /// `a ** b` where either side is a `float`: `[a, b]`, both `float`s. Zero
    /// to a negative power is a `ZeroDivisionError`, a result past `f64`'s
    /// range an `OverflowError`.
    FloatPow,
    /// `hash(n)` of an `int`: `[n]`, `n` modulo `2^61 - 1`.
    HashInt,
    /// `hash(x)` of a `float`: `[x]`, the hash of the `int` equal to it.
    HashFloat,
    /// `hash(text)`: `[text]`.
    HashText,
    /// `hash(items)` of a tuple: the hashes of its items.
    HashTuple,
    /// `hash(value)` of a value of no static type: `[value]`. One that cannot be
    /// hashed raises, as a `__hash__` may, through the panic route a dict's own
    /// hashing takes.
    HashValue,
}

impl PyNumericOp {
    /// Whether the operation can raise, so its call needs an unwind edge.
    #[must_use]
    pub const fn can_raise(self) -> bool {
        !matches!(
            self,
            Self::RoundFloat
                | Self::RoundInt
                | Self::HashInt
                | Self::HashFloat
                | Self::HashText
                | Self::HashTuple
                | Self::HashValue
        )
    }

    /// The Python spelling of the operation, for dumps and diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Parse => "int",
            Self::ParseBase => "int_base",
            Self::FromFloat => "int_from_float",
            Self::ToFloat => "float_from_int",
            Self::TrueDiv => "int_true_div",
            Self::FloorDiv => "int_floor_div",
            Self::Mod => "int_mod",
            Self::Pow => "int_pow",
            Self::PowFloat => "int_pow_float",
            Self::PowMod => "int_pow_mod",
            Self::Shl => "int_shl",
            Self::Shr => "int_shr",
            Self::ToIndex => "int_to_index",
            Self::ToSize => "int_to_size",
            Self::FloatPow => "float_pow",
            Self::Range => "range",
            Self::ParseFloat => "float_parse",
            Self::RoundToInt => "round_to_int",
            Self::RoundFloat => "round_float",
            Self::RoundInt => "round_int",
            Self::Chr => "chr",
            Self::Ord => "ord",
            Self::HashInt => "hash_int",
            Self::HashFloat => "hash_float",
            Self::HashText => "hash_text",
            Self::HashTuple => "hash_tuple",
            Self::HashValue => "hash_value",
        }
    }
}

/// A type Python's `isinstance` tests a value of no static type for
/// (see [`crate::Type::PyValue`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyInstanceTarget {
    /// `int`, which a `bool` is too.
    Int,
    /// `float`, which an `int` is not.
    Float,
    /// `str`.
    Str,
    /// `bool`.
    Bool,
    /// `list`, whatever its items.
    List,
    /// `dict` and its subclasses, whatever their keys and values.
    Dict,
    /// `set`, whatever its items.
    Set,
    /// `frozenset`, whatever its items.
    FrozenSet,
    /// `range`.
    Range,
    /// `tuple`, whatever its items.
    Tuple,
    /// A class of the program, or one below it.
    Class(crate::Symbol),
}

/// An arithmetic operator of Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyArithmeticOp {
    /// `a + b`.
    Add,
    /// `a - b`.
    Sub,
    /// `a * b`.
    Mul,
    /// `a / b`.
    Div,
    /// `a // b`.
    FloorDiv,
    /// `a % b`.
    Mod,
    /// `a ** b`.
    Pow,
    /// `a << b`.
    Shl,
    /// `a >> b`.
    Shr,
    /// `a & b`.
    And,
    /// `a | b`.
    Or,
    /// `a ^ b`.
    Xor,
    /// `a @ b`, which no builtin type answers.
    MatMul,
}

impl PyArithmeticOp {
    /// Every operator.
    pub const ALL: [Self; 13] = [
        Self::Add,
        Self::Sub,
        Self::Mul,
        Self::Div,
        Self::FloorDiv,
        Self::Mod,
        Self::Pow,
        Self::Shl,
        Self::Shr,
        Self::And,
        Self::Or,
        Self::Xor,
        Self::MatMul,
    ];

    /// The Python spelling of `a <op> b` and of `a <op>= b`.
    #[must_use]
    pub const fn spellings(self) -> (&'static str, &'static str) {
        match self {
            Self::Add => ("+", "+="),
            Self::Sub => ("-", "-="),
            Self::Mul => ("*", "*="),
            Self::Div => ("/", "/="),
            Self::FloorDiv => ("//", "//="),
            Self::Mod => ("%", "%="),
            Self::Pow => ("**", "**="),
            Self::Shl => ("<<", "<<="),
            Self::Shr => (">>", ">>="),
            Self::And => ("&", "&="),
            Self::Or => ("|", "|="),
            Self::Xor => ("^", "^="),
            Self::MatMul => ("@", "@="),
        }
    }

    /// The methods that answer it: the left operand's, the right operand's,
    /// and the one of the augmented assignment.
    #[must_use]
    pub const fn methods(self) -> [&'static str; 3] {
        match self {
            Self::Add => ["__add__", "__radd__", "__iadd__"],
            Self::Sub => ["__sub__", "__rsub__", "__isub__"],
            Self::Mul => ["__mul__", "__rmul__", "__imul__"],
            Self::Div => ["__truediv__", "__rtruediv__", "__itruediv__"],
            Self::FloorDiv => ["__floordiv__", "__rfloordiv__", "__ifloordiv__"],
            Self::Mod => ["__mod__", "__rmod__", "__imod__"],
            Self::Pow => ["__pow__", "__rpow__", "__ipow__"],
            Self::Shl => ["__lshift__", "__rlshift__", "__ilshift__"],
            Self::Shr => ["__rshift__", "__rrshift__", "__irshift__"],
            Self::And => ["__and__", "__rand__", "__iand__"],
            Self::Or => ["__or__", "__ror__", "__ior__"],
            Self::Xor => ["__xor__", "__rxor__", "__ixor__"],
            Self::MatMul => ["__matmul__", "__rmatmul__", "__imatmul__"],
        }
    }
}

/// A Python operator whose operand has no static type
/// (see [`crate::Type::PyValue`]), decided by the types the operands hold when
/// it runs. A pair of types with no rule raises `TypeError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyValueOp {
    /// `a + b` or another operator, a dynamic value.
    Arithmetic(PyArithmeticOp),
    /// `a += b` or another one: the value `a` is bound to afterwards. A mutable
    /// container is changed in place.
    InPlace(PyArithmeticOp),
    /// `a < b`, a `bool`.
    Lt,
    /// `a <= b`, a `bool`.
    Lte,
    /// `a > b`, a `bool`.
    Gt,
    /// `a >= b`, a `bool`.
    Gte,
}

/// A step in handling a Python exception, by which `e.__context__` knows which
/// one was being handled when `e` was raised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyHandlingStep {
    /// A `raise` raises it. Answers the exception.
    Raised,
    /// It was caught, or leaves a handler: the runtime may have raised it.
    /// Answers the exception.
    Noted,
    /// Its handler starts. Answers nothing.
    Starts,
    /// Its handler, the innermost one, ends. Answers nothing.
    Ends,
}

/// Declares [`PyJsonOption`] with the keyword of each, as Python spells it.
macro_rules! py_json_options {
    ($($(#[$doc:meta])* $option:ident = $keyword:literal,)+) => {
        /// A keyword of Python's `json.dumps`, by what the runtime is told.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum PyJsonOption {
            $($(#[$doc])* $option,)+
        }

        impl PyJsonOption {
            /// The keyword as Python spells it, which is also the runtime's name.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$option => $keyword,)+
                }
            }

            /// The option of the keyword `name`.
            #[must_use]
            pub fn named(name: &str) -> Option<Self> {
                match name {
                    $($keyword => Some(Self::$option),)+
                    _ => None,
                }
            }
        }
    };
}

py_json_options! {
    /// `indent=`: the `str` one nesting level indents by. An `int` indent is
    /// already spelled as that many spaces.
    Indent = "indent",
    /// `sort_keys=`, a `bool`.
    SortKeys = "sort_keys",
    /// `ensure_ascii=`, a `bool`.
    EnsureAscii = "ensure_ascii",
    /// `separators=`: the `str` after an item and the `str` after a key.
    Separators = "separators",
    /// `allow_nan=`, a `bool`.
    AllowNan = "allow_nan",
    /// `skipkeys=`, a `bool`.
    SkipKeys = "skipkeys",
    /// `default=`: a dynamic value, the function asked for what stands for a
    /// value that JSON has no form for.
    Default = "default",
}

/// What a Python builtin asks of one value whose type argument or run-time
/// type answers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyValueMeasure {
    /// `len(x)`, an `int`.
    Len,
    /// `abs(x)`, a dynamic value.
    Abs,
    /// `-x`, a dynamic value.
    Neg,
    /// `+x`, a dynamic value.
    Pos,
    /// `~x`, a dynamic value.
    Invert,
    /// `int(x)`, an `int`.
    Int,
    /// `float(x)`, a `float`.
    Float,
    /// `x.__index__()` of the bound of a slice, an `int`.
    Index,
    /// `bool(x)`, a `bool`: by `__bool__`, else `__len__`, else true.
    Truth,
}

impl PyValueMeasure {
    /// The type of the answer.
    #[must_use]
    pub const fn answer(self) -> crate::Type {
        match self {
            Self::Len | Self::Int | Self::Index => crate::Type::PyInt,
            Self::Float => crate::Type::Float,
            Self::Truth => crate::Type::Bool,
            Self::Abs | Self::Neg | Self::Pos | Self::Invert => crate::Type::PyValue,
        }
    }

    /// The builtin's name, for dumps and diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Len => "len",
            Self::Abs => "abs",
            Self::Neg => "-",
            Self::Pos => "+",
            Self::Invert => "~",
            Self::Int => "int",
            Self::Float => "float",
            Self::Index => "index",
            Self::Truth => "bool",
        }
    }
}

impl PyValueOp {
    /// Whether the operation answers a `bool`, not another dynamic value.
    #[must_use]
    pub const fn is_ordering(self) -> bool {
        matches!(self, Self::Lt | Self::Lte | Self::Gt | Self::Gte)
    }

    /// The Python spelling of the operation, for dumps and diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Arithmetic(op) => op.spellings().0,
            Self::InPlace(op) => op.spellings().1,
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::Gt => ">",
            Self::Gte => ">=",
        }
    }
}

/// A Python `str` method with `CPython`'s own rules (see the runtime's
/// `py_str.rs`). The receiver is the first operand; every position and count
/// operand is a machine integer, bounds already saturated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PyStrOp {
    /// `s.title()`: `[s]`.
    Title,
    /// `s.capitalize()`: `[s]`.
    Capitalize,
    /// `s.swapcase()`: `[s]`.
    SwapCase,
    /// `s.casefold()`: `[s]`.
    CaseFold,
    /// `s.startswith(affix, start, end)`: `[s, affix, start, end]`, where the
    /// affix is a `str` or a list of them, one of which is enough.
    StartsWith,
    /// `s.endswith(affix, start, end)`: as [`Self::StartsWith`].
    EndsWith,
    /// `s.zfill(width)`: `[s, width]`.
    ZFill,
    /// `s.center(width, fill)`: `[s, width, fill]`; a fill that is not one
    /// character is a `TypeError`.
    Center,
    /// `s.ljust(width, fill)`: `[s, width, fill]`.
    LJust,
    /// `s.rjust(width, fill)`: `[s, width, fill]`.
    RJust,
    /// `s.count(sub, start, end)`: `[s, sub, start, end]`.
    Count,
    /// `s.find(sub, start, end)`: `[s, sub, start, end]`.
    Find,
    /// `s.rfind(sub, start, end)`: `[s, sub, start, end]`.
    RFind,
    /// `s.index(sub, start, end)`: `[s, sub, start, end]`; `ValueError`
    /// when absent.
    Index,
    /// `s.rindex(sub, start, end)`: `[s, sub, start, end]`.
    RIndex,
    /// `s.split(None, maxsplit)`: `[s, maxsplit]`.
    SplitWhitespace,
    /// `s.rsplit(None, maxsplit)`: `[s, maxsplit]`.
    RSplitWhitespace,
    /// `s.split(sep, maxsplit)`: `[s, sep, maxsplit]`; an empty `sep` is a
    /// `ValueError`.
    Split,
    /// `s.rsplit(sep, maxsplit)`: `[s, sep, maxsplit]`.
    RSplit,
    /// `s.replace(old, new, count)`: `[s, old, new, count]`.
    Replace,
    /// `s.strip(chars)`: `[s, chars]`.
    StripChars,
    /// `s.lstrip(chars)`: `[s, chars]`.
    LStripChars,
    /// `s.rstrip(chars)`: `[s, chars]`.
    RStripChars,
    /// `ascii(x)`'s escaping of `repr(x)`: `[text]`, every non-ASCII code
    /// point as `\xhh`, `\uhhhh` or `\Uhhhhhhhh`.
    AsciiEscape,
    /// `s.partition(sep)`: `[s, sep]`, a `(head, sep, tail)` tuple split at
    /// the first `sep`; an empty `sep` is a `ValueError`.
    Partition,
    /// `s.rpartition(sep)`: `[s, sep]`, split at the last `sep`.
    RPartition,
    /// `s.splitlines(keepends)`: `[s, keepends]`, split at every line
    /// boundary `CPython` recognizes.
    SplitLines,
    /// `s.expandtabs(tabsize)`: `[s, tabsize]`.
    ExpandTabs,
}

impl PyStrOp {
    /// The Python method name, for dumps and diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Capitalize => "capitalize",
            Self::SwapCase => "swapcase",
            Self::CaseFold => "casefold",
            Self::StartsWith => "startswith",
            Self::EndsWith => "endswith",
            Self::ZFill => "zfill",
            Self::Center => "center",
            Self::LJust => "ljust",
            Self::RJust => "rjust",
            Self::Count => "count",
            Self::Find => "find",
            Self::RFind => "rfind",
            Self::Index => "index",
            Self::RIndex => "rindex",
            Self::SplitWhitespace => "split_whitespace",
            Self::RSplitWhitespace => "rsplit_whitespace",
            Self::Split => "split",
            Self::RSplit => "rsplit",
            Self::Replace => "replace",
            Self::StripChars => "strip",
            Self::LStripChars => "lstrip",
            Self::RStripChars => "rstrip",
            Self::AsciiEscape => "ascii_escape",
            Self::Partition => "partition",
            Self::RPartition => "rpartition",
            Self::SplitLines => "splitlines",
            Self::ExpandTabs => "expandtabs",
        }
    }

    /// Whether the method can raise, so its call needs an unwind edge.
    #[must_use]
    pub const fn can_raise(self) -> bool {
        matches!(
            self,
            Self::Center
                | Self::LJust
                | Self::RJust
                | Self::Index
                | Self::RIndex
                | Self::Split
                | Self::RSplit
                | Self::Partition
                | Self::RPartition
        )
    }
}

/// A directly lowered numeric predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumericPredicateOp {
    /// Test whether a number is finite.
    IsFinite,
    /// Test whether a number is an integer.
    IsInteger,
    /// Test whether a number is an integer inside the IEEE-754 double
    /// exactly-representable range (`Number.isSafeInteger`).
    IsSafeInteger,
    /// Test whether a number is NaN.
    IsNaN,
}

/// Which side of a string trim operation is lowered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringTrimSide {
    /// Trim both leading and trailing whitespace.
    Both,
    /// Trim leading whitespace.
    Start,
    /// Trim trailing whitespace.
    End,
}

/// A directly lowered set removal operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetRemoveOp {
    /// Return whether an item was removed.
    Delete,
    /// Ignore missing items and return `None`.
    Discard,
    /// Panic when the item is missing and return `None`.
    Remove,
}

/// A directly lowered set algebra operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetBinaryOp {
    /// Return items in either set.
    Union,
    /// Return items in both sets.
    Intersection,
    /// Return items in the left set but not the right set.
    Difference,
    /// Return items present in exactly one set.
    SymmetricDifference,
}

/// A directly lowered set relation predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetRelationOp {
    /// Test whether the left set is a subset of the right set.
    IsSubset,
    /// Test whether the left set is a superset of the right set.
    IsSuperset,
    /// Test whether the left set is a PROPER subset of the right set: a
    /// subset with fewer items (Python's `a < b`).
    IsProperSubset,
    /// Test whether the left set is a PROPER superset of the right set: a
    /// superset with more items (Python's `a > b`).
    IsProperSuperset,
}

/// A directly lowered set projection operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetProjectionOp {
    /// Project set values.
    Values,
    /// Project item-item entries.
    Entries,
}

/// A directly lowered string affix test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringAffixOp {
    /// Test for a prefix.
    StartsWith,
    /// Test for a suffix.
    EndsWith,
}

/// A directly lowered string search operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringSearchOp {
    /// Find the first occurrence.
    Find,
    /// Find the last occurrence.
    RFind,
    /// `String.prototype.search(pattern)`: the UTF-16 index of the first
    /// match of a regular expression (a string needle is compiled as one), or
    /// `-1`. Ignores the pattern's `lastIndex` and `g` flag, as the spec does.
    Regex,
}

/// A directly lowered string replacement operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringReplaceOp {
    /// Replace only the first match.
    First,
    /// Replace every match.
    All,
}

/// One argument a regex replacement CALLBACK receives, in source order.
///
/// ECMA-262 `RegExp.prototype[@@replace]` calls the replacer with a fixed
/// argument list — `(matched, p1, …, pN, position, string)` where `N` is the
/// pattern's capture-group count — and a callback simply declares a prefix of
/// it. Recording the resolved *role* of each declared parameter keeps the
/// spec's positional rule in the frontend, where the pattern's group count is
/// known, instead of forcing the emitter to re-derive it from the pattern text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegexReplaceArg {
    /// The whole matched substring (`matched`, always argument 0).
    Matched,
    /// Capture group `n` (1-based), `undefined` when the group did not
    /// participate in the match.
    Capture(u32),
    /// The offset of the match within the subject string (`position`).
    Position,
    /// The whole subject string the replacement is running over (`string`).
    Source,
}

/// A regex replacer's resolved argument roles as `matched,p1,position`, so a
/// dump shows WHICH spec arguments a callback receives, not merely that it has
/// some.
#[must_use]
pub fn regex_replace_args_text(args: &[RegexReplaceArg]) -> String {
    args.iter()
        .map(|arg| match arg {
            RegexReplaceArg::Matched => "matched".to_owned(),
            RegexReplaceArg::Capture(index) => format!("p{index}"),
            RegexReplaceArg::Position => "position".to_owned(),
            RegexReplaceArg::Source => "source".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Which of the four ECMA-262 URI transcoding globals an operation is.
///
/// ECMA-262 §19.2.6 defines all four from two algorithms (`Encode` / `Decode`)
/// parameterized by a character set, and the four differ *only* in that set:
/// the `*Component` pair treats the URI reserved separators
/// `; / ? : @ & = + $ , #` as ordinary data, while the non-component pair
/// leaves them alone so a full URI's structure survives a round trip. Carrying
/// the variant in the IR keeps that one distinction in one place instead of
/// four near-identical nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UriTranscodeOp {
    /// `encodeURI(value)` — escape everything outside the full-URI set.
    Encode,
    /// `encodeURIComponent(value)` — also escape the reserved separators.
    EncodeComponent,
    /// `decodeURI(value)` — unescape everything except the reserved separators.
    Decode,
    /// `decodeURIComponent(value)` — unescape everything.
    DecodeComponent,
}

impl UriTranscodeOp {
    /// Whether this operation can fail on malformed input.
    ///
    /// Both decoders throw a `URIError` for input that is not well-formed
    /// percent-encoding; the encoders are total over Rust `&str`, because the
    /// only ECMA-262 encoding failure is a lone surrogate and a `&str` cannot
    /// hold one.
    #[must_use]
    pub const fn is_fallible(self) -> bool {
        //~ Every one can throw a `URIError`: a decoder on malformed
        //~ percent-encoding, an encoder on a lone surrogate.
        matches!(
            self,
            Self::Decode | Self::DecodeComponent | Self::Encode | Self::EncodeComponent
        )
    }
}

/// The bound rule a `StringSlice` applies to its `start` and `end` operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringSliceKind {
    /// `slice(start, end)` (and a Python `s[start:end]`): a negative bound
    /// counts from the end.
    Slice,
    /// JavaScript `substring(start, end)`: bounds clamp to `[0, length]`, NaN
    /// is 0, and the smaller bound starts the result.
    Substring,
    /// JavaScript `substr(start, length)`: `end` is a LENGTH; a negative start
    /// counts from the end.
    Substr,
}

/// What one number of a [`crate::ExprKind::StringFromCodes`] stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextCodeKind {
    /// One UTF-16 code unit, taken modulo 2^16 (`String.fromCharCode`).
    CodeUnit,
    /// One code point (`String.fromCodePoint`).
    CodePoint,
}

/// A directly lowered string padding operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringPadOp {
    /// Pad the start of the string.
    Start,
    /// Pad the end of the string.
    End,
}

/// A directly lowered string character predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StringPredicateOp {
    /// Test for digit characters.
    IsDigit,
    /// Test for alphabetic characters.
    IsAlpha,
    /// Test for alphanumeric characters.
    IsAlnum,
    /// Test for whitespace characters (Python's `str.isspace`).
    IsSpace,
    /// Test that the string has a cased character and no lowercase one
    /// (Python's `str.isupper`).
    IsUpper,
    /// Test that the string has a cased character and no uppercase one
    /// (Python's `str.islower`).
    IsLower,
}

/// The pattern-taking `String.prototype` method an erased receiver calls.
///
/// On an erased receiver the method is resolved at run time: a string answers
/// `String.prototype[method]` (a non-`RegExp` pattern is `new RegExp(pattern)`),
/// and any other value answers its own member, exactly as JavaScript's
/// property lookup decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErasedPatternMethod {
    /// `receiver.match(pattern)`.
    Match,
    /// `receiver.search(pattern)`.
    Search,
}

/// A `String.prototype` method that takes a `RegExp` only with the `g` flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlobalPatternMethod {
    /// `text.replaceAll(pattern, replacement)`.
    ReplaceAll,
    /// `text.matchAll(pattern)`.
    MatchAll,
}

/// A directly lowered `node:events` `EventEmitter` operation.
///
/// The receiver is a concrete emitter, so which member was named is decided
/// statically, exactly as for the fetch types. What the emitter STORES is
/// erased, and that is a genuine dynamic boundary rather than a convenience:
/// a listener's signature is not knowable from the event name (`on('data', cb)`
/// takes a chunk, `on('end', cb)` takes nothing), `emit` passes an arbitrary
/// positional list decided by the emitting site, and one emitter holds
/// listeners for many events at once. The store is therefore heterogeneous and
/// keyed by a runtime string, which no concrete type, generated union or scoped
/// generic can express.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventEmitterOp {
    /// `on(name, listener)` / `addListener`: append a listener.
    On,
    /// `once(name, listener)`: append a listener that fires at most once.
    Once,
    /// `off(name, listener)` / `removeListener`: remove one instance.
    Off,
    /// `removeAllListeners(name)`: remove every listener for a name.
    RemoveAll,
    /// `emit(name, ...args)`: call the registered listeners in order.
    Emit,
    /// `listenerCount(name)`.
    ListenerCount,
}

/// A `node:sqlite` database or statement operation.
///
/// The receiver decides the family: `Exec`, `Prepare` and `Close` act on a
/// `DatabaseSync`, `All`, `Get` and `Run` on a `StatementSync`. Statement
/// parameters are passed erased, because SQL binds them by position or name
/// from whatever values the call supplies (`null`, number, bigint, string,
/// bytes), and rows come back erased because their columns are decided by the
/// SQL text at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SqliteOp {
    /// `db.exec(sql)`: run one or more statements, no parameters, no result.
    Exec,
    /// `db.prepare(sql)`: compile a statement.
    Prepare,
    /// `db.close()`.
    Close,
    /// `statement.all(...params)`: every row.
    All,
    /// `statement.get(...params)`: the first row, or `undefined`.
    Get,
    /// `statement.run(...params)`: `{ changes, lastInsertRowid }`.
    Run,
}

/// A directly lowered `node:http` `Server` operation.
///
/// Three operations and no more, because that is the whole of what a server
/// object does once it exists: start, stop, and say where it is bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpServerOp {
    /// `listen(port[, host][, callback])`: bind, start accepting, answer the
    /// server.
    ///
    /// Synchronous, exactly as in Node: the bind happens before `listen`
    /// returns — which is what makes `server.listen(0); server.address()` a
    /// legal pair — and only the accept loop is deferred. The callback runs
    /// after the bind, in the same turn.
    Listen,
    /// `close()`: stop accepting and release the process.
    Close,
    /// `address()`: the bound address, or null when not listening.
    ///
    /// Answers the PORT rather than Node's `{ address, family, port }` record,
    /// because a record would need a generated struct for a shape whose other
    /// two fields nothing here can vary: the modeled `listen` binds IPv4
    /// loopback or the given host, and the family follows from the host.
    Address,
}

/// A directly lowered `node:http` `IncomingMessage` property read.
///
/// Only reads: everything else an `IncomingMessage` does is an
/// [`EventEmitterOp`], because Node's `IncomingMessage` extends `EventEmitter`
/// and Smelt models that by composition — the same listener list, reached
/// through the same operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IncomingMessageOp {
    /// `method`: the request method, uppercased as it arrived.
    Method,
    /// `url`: the request target — path and query only, as Node reports it.
    Url,
    /// `headers`: the lower-cased header map.
    ///
    /// A plain record, NOT a `Headers`. Node's `IncomingMessage.headers` is an
    /// object with lower-cased keys and no methods; modeling it as the fetch
    /// `Headers` type would hand the source a `get`/`has` surface the runtime
    /// it is imitating does not have.
    Headers,
}

/// A directly lowered `node:http` `ServerResponse` operation.
///
/// The only modeled surface with a WRITE (`res.statusCode = 200`). It is here
/// rather than in a general member-assignment path because the assignment has
/// a real operation behind it — the status line of a response that has not been
/// sent yet — and not a struct field to store into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerResponseOp {
    /// `statusCode`: read the pending status code.
    StatusCode,
    /// `statusCode = n`: set the pending status code.
    SetStatusCode,
    /// `setHeader(name, value)`.
    SetHeader,
    /// `getHeader(name)`: the pending value, or null.
    GetHeader,
    /// `writeHead(status[, headers])`: set the status and merge headers.
    WriteHead,
    /// `write(chunk)`: append to the body.
    Write,
    /// `end([chunk])`: append and send.
    End,
}

/// A directly lowered WHATWG `Request` operation.
///
/// The same shape as [`ResponseOp`], and separate from it because the two types
/// share only their body: a request has a url and a method where a response has
/// a status line, so one enum covering both would have variants that are
/// invalid for half its receivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestOp {
    /// `url`: the WHATWG-serialized request URL.
    Url,
    /// `method`: the normalized HTTP method.
    Method,
    /// `headers`: the request's `Headers` list.
    Headers,
    /// `bodyUsed`: whether a reader has consumed the body.
    BodyUsed,
    /// `body`: the body HANDLE, or absent when there is no body.
    ///
    /// The spec's `body` is a `ReadableStream | null`, and Smelt models the
    /// stream as the handle itself (`StdlibClass::ReadableStream`): present or
    /// absent, passable back to a constructor, and nothing else. `null` is the
    /// "no body" case — `new Response(null).body` is `null` while
    /// `new Response("").body` is a stream — which the payload distinguishes,
    /// so the read answers an `Optional`.
    Body,
    /// `text()`: the body decoded as UTF-8. Async, and consumes the body.
    Text,
    /// `json()`: the body parsed as JSON; see `ResponseOp::Json`.
    Json,
    /// `formData()`: the body parsed as a form. Async, and consumes the body.
    ///
    /// Beside `Text` rather than under it because it answers a different type,
    /// but the same body reader underneath: single-use, and a second call is
    /// the spec's `TypeError`.
    FormData,
    /// `arrayBuffer()`: the body's bytes as storage. Async, and consumes it.
    ArrayBuffer,
    /// `bytes()`: the body's bytes as a `Uint8Array`. Async, and consumes it.
    Bytes,
    /// `clone()`: a copy whose body is independently readable.
    Clone,
    /// `signal`: the request's `AbortSignal`.
    ///
    /// Every request HAS one — the member is never `null`, so it is not
    /// optional — and reads of it answer the SAME signal, which is what
    /// `request.signal === request.signal` observes.
    Signal,
    /// A STORED `RequestInit` member read back off the request.
    ///
    /// One variant for the whole family rather than eight, because they differ
    /// in nothing a dispatch site cares about: each is a scalar the constructor
    /// stored and the getter answers unchanged. [`RequestInitMember`] carries
    /// which one, the same way `DataView`'s accessor name carries its element
    /// kind instead of twenty rules.
    Init(RequestInitMember),
}

/// A `RequestInit` member that a `Request` STORES and answers unchanged.
///
/// These are the eight members of the spec's `RequestInit` that are neither
/// part of the request's transport identity (`method`, `headers`, `body`) nor a
/// live object (`signal`): each is a scalar fixed at construction and read back
/// through a read-only getter. They share one enum because they share their
/// whole lifecycle — a default, an init override, a copy on `clone()`, and a
/// getter — and only their spelling, their type and their default differ, which
/// is exactly the table below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestInitMember {
    /// `cache`: the spec's cache mode. Default `"default"`.
    Cache,
    /// `credentials`: the credentials mode. Default `"same-origin"`.
    Credentials,
    /// `integrity`: the subresource-integrity metadata. Default `""`.
    Integrity,
    /// `keepalive`: whether the request outlives its page. Default `false`.
    Keepalive,
    /// `mode`: the request mode. Default `"cors"` for a constructed request.
    Mode,
    /// `redirect`: the redirect mode. Default `"follow"`.
    Redirect,
    /// `referrer`: the serialized referrer, or `"about:client"`.
    Referrer,
    /// `referrerPolicy`: the referrer policy. Default `""`.
    ReferrerPolicy,
}

impl RequestInitMember {
    /// Every stored member, in the order the spec's dictionary lists them.
    pub const ALL: [Self; 8] = [
        Self::Cache,
        Self::Credentials,
        Self::Integrity,
        Self::Keepalive,
        Self::Mode,
        Self::Redirect,
        Self::Referrer,
        Self::ReferrerPolicy,
    ];

    /// The member's TypeScript/JavaScript property spelling.
    #[must_use]
    pub const fn property_name(self) -> &'static str {
        match self {
            Self::Cache => "cache",
            Self::Credentials => "credentials",
            Self::Integrity => "integrity",
            Self::Keepalive => "keepalive",
            Self::Mode => "mode",
            Self::Redirect => "redirect",
            Self::Referrer => "referrer",
            Self::ReferrerPolicy => "referrerPolicy",
        }
    }

    /// The member's field and getter spelling in generated Rust.
    #[must_use]
    pub const fn field_name(self) -> &'static str {
        match self {
            Self::ReferrerPolicy => "referrer_policy",
            other @ (Self::Cache
            | Self::Credentials
            | Self::Integrity
            | Self::Keepalive
            | Self::Mode
            | Self::Redirect
            | Self::Referrer) => other.property_name(),
        }
    }

    /// The member named by a JavaScript property spelling, when it is one.
    #[must_use]
    pub fn from_property_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|member| member.property_name() == name)
    }

    /// Whether the member's value is a `boolean` rather than a `string`.
    ///
    /// `keepalive` is the only one; the rest are spec enumerations, which `WebIDL`
    /// surfaces as strings.
    #[must_use]
    pub const fn is_boolean(self) -> bool {
        matches!(self, Self::Keepalive)
    }

    /// The member's default as a Rust literal expression.
    ///
    /// These are the values Node 22 answers for `new Request(url)`, which are
    /// the spec's own: a request constructed from a URL is `"cors"`/`"follow"`/
    /// `"same-origin"`, its referrer is the client, `cache` is `default`,
    /// `keepalive` is `false`, and `integrity` and `referrerPolicy` are empty.
    #[must_use]
    pub const fn default_rust_literal(self) -> &'static str {
        match self {
            Self::Cache => "\"default\".to_owned()",
            Self::Credentials => "\"same-origin\".to_owned()",
            Self::Integrity | Self::ReferrerPolicy => "String::new()",
            Self::Keepalive => "false",
            Self::Mode => "\"cors\".to_owned()",
            Self::Redirect => "\"follow\".to_owned()",
            Self::Referrer => "\"about:client\".to_owned()",
        }
    }

    /// Whether a NON-EMPTY init resets the member to its default instead of
    /// copying it from a `Request` input.
    ///
    /// The spec's `Request` constructor copies every stored member from a
    /// `Request` input, then — "if init is not empty" — puts the referrer and
    /// the referrer policy back to their defaults, because a request being
    /// re-initialized is a new request as far as referrer leakage goes. Node 22
    /// agrees: `new Request(src, { method: 'POST' }).referrer` is
    /// `"about:client"` even though `src.referrer` was set, while
    /// `new Request(src, {}).referrer` still copies. Node 24 (undici 7) treats
    /// EVERY init as non-empty (its dictionary defaults `priority`), so there
    /// the reset applies to `new Request(src)` and `new Request(src, {})` too;
    /// the Rust backend follows the pinned Node 24 .
    #[must_use]
    pub const fn resets_on_non_empty_init(self) -> bool {
        matches!(self, Self::Referrer | Self::ReferrerPolicy)
    }
}

/// A directly lowered WHATWG `Response` operation.
///
/// One enum for the whole surface, like [`HeadersOp`], and for the same reason:
/// the receiver is a concrete `Response` value, so which member was named is
/// decided statically at the call site and the runtime never inspects a tag.
///
/// Data properties and methods share the enum because they share that property.
/// `status` is a read and `text()` is a call in the *source*, but both are one
/// operation on a concrete receiver here, and splitting them would only mean two
/// dispatch paths that must agree about the same receiver type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResponseOp {
    /// `status`: the HTTP status code.
    Status,
    /// `ok`: whether `status` is in the 200-299 range.
    ///
    /// Derived rather than stored, because the spec derives it: assigning a new
    /// status has to move `ok` with it.
    Ok,
    /// `statusText`: the reason phrase.
    StatusText,
    /// `headers`: the response's `Headers` list.
    Headers,
    /// `bodyUsed`: whether a reader has consumed the body.
    BodyUsed,
    /// `body`: the body HANDLE, or absent when there is no body.
    ///
    /// The spec's `body` is a `ReadableStream | null`, and Smelt models the
    /// stream as the handle itself (`StdlibClass::ReadableStream`): present or
    /// absent, passable back to a constructor, and nothing else. `null` is the
    /// "no body" case — `new Response(null).body` is `null` while
    /// `new Response("").body` is a stream — which the payload distinguishes,
    /// so the read answers an `Optional`.
    Body,
    /// `text()`: the body decoded as UTF-8. Async, and consumes the body.
    Text,
    /// `json()`: the body decoded as UTF-8 and parsed as JSON. Async, consumes
    /// the body, and rejects with a `SyntaxError` on malformed text. The value
    /// is `Promise<any>` in the spec: JSON text has no static shape, so the
    /// parsed value is the erased carrier (a genuine dynamic boundary, the same
    /// one `JSON.parse` crosses).
    Json,
    /// `formData()`: the body parsed as a form. Async, and consumes the body.
    FormData,
    /// `arrayBuffer()`: the body's bytes as storage. Async, and consumes it.
    ///
    /// Its own variant rather than a flavour of [`Self::Bytes`] because the two
    /// answer DIFFERENT types: storage (`ArrayBuffer.isView` false) against an
    /// element view (true).
    ArrayBuffer,
    /// `bytes()`: the body's bytes as a `Uint8Array`. Async, and consumes it.
    Bytes,
    /// `clone()`: a copy whose body is independently readable.
    Clone,
}

/// A directly lowered WHATWG `Headers` operation.
///
/// One enum for the whole surface, in the shape of the other lowered-intrinsic
/// operation enums: the receiver is a concrete `Headers` value, so the operation
/// is selected statically at the call site and the runtime never inspects a tag
/// to find out which method was called. The WHATWG semantics each variant
/// carries (case-insensitive names, comma-joined reads, the `Set-Cookie`
/// carve-out) live in the generated runtime type; this enum only names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeadersOp {
    /// `get(name)`: the comma-joined values for a name, or `null`.
    Get,
    /// `has(name)`.
    Has,
    /// `set(name, value)`: replace every value for a name.
    Set,
    /// `append(name, value)`: add a value, keeping existing ones.
    Append,
    /// `delete(name)`.
    Delete,
    /// `keys()`: header names, sorted and deduplicated.
    Keys,
    /// `values()`: header values in name order.
    Values,
    /// `entries()`: name/value pairs in name order.
    Entries,
    /// `getSetCookie()`: every `Set-Cookie` value, uncombined.
    GetSetCookie,
}

/// A directly lowered WHATWG `URLSearchParams` operation.
///
/// Same shape as [`HeadersOp`] and for the same reason: the receiver is a
/// concrete value, so the operation is selected statically. The semantics differ
/// from `Headers` in ways the runtime type carries — names are case-SENSITIVE,
/// `get` answers the FIRST value rather than a comma-joined one, iteration is
/// insertion-ordered rather than sorted, and the value has a
/// `application/x-www-form-urlencoded` serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UrlSearchParamsOp {
    /// `get(name)`: the first value for a name, or `null`.
    Get,
    /// `getAll(name)`: every value for a name, in order.
    GetAll,
    /// `has(name)`.
    Has,
    /// `set(name, value)`: replace the first value and drop the rest.
    Set,
    /// `append(name, value)`.
    Append,
    /// `delete(name)`.
    Delete,
    /// `sort()`: stable sort by name.
    Sort,
    /// `toString()`: the urlencoded serialization.
    ToText,
    /// `keys()`: names in insertion order.
    Keys,
    /// `values()`: values in insertion order.
    Values,
    /// `entries()`: name/value pairs in insertion order.
    Entries,
}

/// A directly lowered WHATWG `TextEncoder` member.
///
/// Same shape as the other lowered-intrinsic operation enums: the receiver is a
/// concrete `TextEncoder`, so the member is selected statically. The spec fixes
/// the encoder's encoding at UTF-8 and gives it no state, so both members are
/// pure functions of the argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextEncoderOp {
    /// `encode(input)`: the UTF-8 bytes of a string, as a byte view.
    Encode,
    /// `encoding`: always `"utf-8"`.
    Encoding,
}

/// A directly lowered WHATWG `TextDecoder` member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextDecoderOp {
    /// `decode(input)`: a byte view read back as a string.
    ///
    /// Malformed UTF-8 becomes U+FFFD, which is the spec's non-`fatal`
    /// behaviour and exactly `String::from_utf8_lossy`.
    Decode,
    /// `encoding`: the decoder's normalized encoding label.
    Encoding,
}

/// One direction of the base64 codec: `btoa` or `atob`.
///
/// Both directions are FALLIBLE, unlike the URI transcoders where only the
/// decoders can throw: `btoa` refuses a code point above U+00FF because there
/// is no byte for it, and `atob` refuses a string that is not base64. Each
/// throws the branded `InvalidCharacterError` `DOMException` the spec names, so
/// the split that [`UriTranscodeOp::is_fallible`] records has no analogue here
/// — there is nothing to record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Base64Op {
    /// `btoa(text)`: the base64 of a byte string (each code unit one byte).
    Encode,
    /// `atob(text)`: the byte string a base64 string encodes.
    Decode,
}

impl Base64Op {
    /// The global's source name, which is also how both dumps print the op.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Encode => "btoa",
            Self::Decode => "atob",
        }
    }
}

/// What a read of a source binding raises when the binding has not been
/// assigned yet, by the rule of the language the read was written in.
///
/// Carried by `BindingCheck`: the definite-assignment analysis in MIR lowering
/// picks the variant from the body's language and from where the binding
/// lives, and codegen raises exactly that error, so a `try`/`except` or
/// `try`/`catch` the source wrote catches it like any other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnboundRead {
    /// JavaScript's temporal dead zone: a `let`, `const`, `class` or function
    /// binding read before its declaration ran. `ReferenceError: Cannot access
    /// 'x' before initialization`.
    JsTemporalDeadZone,
    /// A Python function local read before any assignment reached it.
    /// `UnboundLocalError: cannot access local variable 'x' where it is not
    /// associated with a value`.
    PyLocal,
    /// A Python free variable: a nested function read a local of an enclosing
    /// function that is not assigned yet. `NameError: cannot access free
    /// variable 'x' where it is not associated with a value in enclosing scope`.
    PyFreeVariable,
    /// A Python module-level name read before it is bound. `NameError: name 'x'
    /// is not defined`.
    PyGlobal,
}

impl UnboundRead {
    /// How both dumps name the error the read raises.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::JsTemporalDeadZone => "tdz",
            Self::PyLocal => "unbound_local",
            Self::PyFreeVariable => "unbound_free",
            Self::PyGlobal => "unbound_global",
        }
    }
}

/// Which `Number.prototype` formatting method a [`NumericFormat`] op runs.
///
/// The four methods share one shape -- a receiver, one optional integer
/// argument checked against a fixed range, a string result -- and one
/// runtime family, so they are one op rather than four.
///
/// [`NumericFormat`]: crate::ExprKind::NumericFormat
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumericFormatMethod {
    /// `toFixed(digits)`: fixed-point, `digits` fractional digits (default 0).
    Fixed,
    /// `toPrecision(digits)`: `digits` significant digits; absent is `String(x)`.
    Precision,
    /// `toExponential(digits)`: exponential, `digits` fractional digits;
    /// absent is the shortest round-trip mantissa.
    Exponential,
    /// `toString(radix)`: the digits in base `radix`, fractions included.
    Radix,
}

impl NumericFormatMethod {
    /// The method's JavaScript name, which is also how both dumps print it and
    /// what the runtime's checked formatter dispatches on.
    #[must_use]
    pub const fn js_name(self) -> &'static str {
        match self {
            Self::Fixed => "toFixed",
            Self::Precision => "toPrecision",
            Self::Exponential => "toExponential",
            Self::Radix => "toString",
        }
    }

    /// The method by its JavaScript name, for the three whose name is unique
    /// to `Number.prototype` (`toString` is everyone's, so it is not looked up
    /// by name).
    #[must_use]
    pub fn from_js_name(name: &str) -> Option<Self> {
        match name {
            "toFixed" => Some(Self::Fixed),
            "toPrecision" => Some(Self::Precision),
            "toExponential" => Some(Self::Exponential),
            _ => None,
        }
    }

    /// The integer range the argument must fall in after `ToIntegerOrInfinity`;
    /// outside it the method throws a `RangeError`.
    #[must_use]
    pub const fn argument_range(self) -> (f64, f64) {
        match self {
            Self::Fixed | Self::Exponential => (0.0, 100.0),
            Self::Precision => (1.0, 100.0),
            Self::Radix => (2.0, 36.0),
        }
    }
}

/// One of Python's division operators over two `int`s or two `float`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PythonDivisionOp {
    /// `a / b`: true division, over two `float`s.
    TrueDiv,
    /// `a // b`: the quotient rounded toward negative infinity.
    FloorDiv,
    /// `a % b`: the remainder with the sign of the divisor.
    Mod,
}

impl PythonDivisionOp {
    /// The operator as Python spells it, which is also how both dumps print it.
    #[must_use]
    pub const fn source_text(self) -> &'static str {
        match self {
            Self::TrueDiv => "/",
            Self::FloorDiv => "//",
            Self::Mod => "%",
        }
    }
}

/// A call into a modeled Node host module (`node:path`, `node:crypto`'s hasher).
///
/// One node for every host-module function whose implementation is a runtime
/// helper, grouped by module so the MIR and codegen plumbing is written once:
/// a new function is a new variant here plus its helper, not a new node kind in
/// every layer. Which members of a group can throw is recorded by
/// [`Self::is_fallible`], which decides whether MIR lowers the call as an
/// infallible rvalue or as a call terminator with an unwind edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostModuleOp {
    /// A `node:path` function (the POSIX flavour).
    Path(PathOp),
    /// A `node:crypto` `createHash` / `Hash` member.
    Hash(HashOp),
}

impl HostModuleOp {
    /// Whether this call can throw a catchable JavaScript error.
    ///
    /// The path functions are total over strings. Every hasher member can
    /// throw: `createHash` rejects an unknown algorithm ("Digest method not
    /// supported"), and `update`/`digest` on a finalized hash throw
    /// `ERR_CRYPTO_HASH_FINALIZED` ("Digest already called").
    #[must_use]
    pub const fn is_fallible(self) -> bool {
        matches!(self, Self::Hash(_))
    }

    /// The dotted source name both dumps print (`path.join`, `hash.update`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Path(op) => op.name(),
            Self::Hash(op) => op.name(),
        }
    }
}

/// A `node:path` function on the POSIX profile.
///
/// Arguments, in HIR: `Join`/`Resolve` take ONE `List<String>` (their source
/// rest parameter, spreads already packed); `Relative` takes `from, to`;
/// `Basename` takes the path and an optional suffix; every other op takes the
/// one path. `IsAbsolute` answers a `Bool`, every other op a `String`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathOp {
    /// `path.join(...segments)`.
    Join,
    /// `path.resolve(...segments)`, against the process working directory.
    Resolve,
    /// `path.normalize(path)`.
    Normalize,
    /// `path.dirname(path)`.
    Dirname,
    /// `path.basename(path, suffix?)`.
    Basename,
    /// `path.extname(path)`.
    Extname,
    /// `path.relative(from, to)`.
    Relative,
    /// `path.isAbsolute(path)`.
    IsAbsolute,
}

impl PathOp {
    /// The dotted source name both dumps print.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Join => "path.join",
            Self::Resolve => "path.resolve",
            Self::Normalize => "path.normalize",
            Self::Dirname => "path.dirname",
            Self::Basename => "path.basename",
            Self::Extname => "path.extname",
            Self::Relative => "path.relative",
            Self::IsAbsolute => "path.isAbsolute",
        }
    }
}

/// A `node:crypto` hasher operation.
///
/// Arguments, in HIR: `Create` takes the algorithm name; `Update` takes the
/// `Hash` receiver, the data and an optional input encoding; `DigestText`
/// takes the receiver and the output encoding; `DigestBytes` takes the
/// receiver alone. `Create`/`Update` answer the `Hash`, `DigestText` a
/// `String` and `DigestBytes` the digest bytes as a `Uint8Array` (which the
/// frontend wraps into the `Buffer` the source is typed with).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HashOp {
    /// `createHash(algorithm)`.
    Create,
    /// `hash.update(data, inputEncoding?)`, answering the same hash.
    Update,
    /// `hash.digest(encoding)`: the digest as encoded text.
    DigestText,
    /// `hash.digest()`: the digest bytes.
    DigestBytes,
}

impl HashOp {
    /// The dotted source name both dumps print.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Create => "crypto.createHash",
            Self::Update => "hash.update",
            Self::DigestText => "hash.digest_text",
            Self::DigestBytes => "hash.digest_bytes",
        }
    }
}

/// A directly lowered member of the concrete typed-array family.
///
/// One enum for both halves of the family — the element VIEW
/// (`SmeltTypedArray`) and its byte STORAGE (`SmeltArrayBuffer`) — because
/// every member here is a spec member whose name the two halves share where
/// they both have it (`byteLength`, `slice`). The receiver's own type decides
/// which implementation runs, exactly as it does in JavaScript, so codegen
/// renders one method call and Rust resolves it; the alternative was two
/// enums whose overlapping arms could drift.
///
/// The element KIND is not here. It is a runtime property of the value, so
/// `length` (element count) and `byteLength` (byte count) are one op each and
/// differ at run time by the receiver's width, rather than one op per width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ByteArrayOp {
    /// `length`: the element count.
    Length,
    /// `byteLength`: the byte count.
    ByteLength,
    /// `byteOffset`: where a view starts in its buffer.
    ByteOffset,
    /// `buffer`: the view's storage, SHARED rather than copied.
    Buffer,
    /// `subarray(start?, end?)`: another view over the SAME storage.
    Subarray,
    /// `slice(start?, end?)`: a COPY of a range, in fresh storage.
    Slice,
    /// `set(source, offset?)`: copy elements in, converting per element.
    Set,
    /// `fill(value, start?, end?)`: write one value across a range.
    Fill,
    /// The view's decoded elements, at its own width and signedness.
    ///
    /// Not a spec member name: it is what iteration, spreading and
    /// `Array.from(view)` all need, and giving them one op keeps the decode in
    /// a single place rather than in each consumer.
    Elements,
    /// The view's own enumerable property NAMES: its element indices as strings.
    ///
    /// A typed array's own properties are exactly its indexed elements —
    /// `length`/`byteLength`/`byteOffset`/`buffer` are prototype accessors — so
    /// `Object.keys(view)` is `["0", "1", ...]`. Answering it from the concrete
    /// value is what keeps the enumeration off the erased record: the erased
    /// face computes the same answer from a marker record, and going through
    /// one for a value whose length is right here is erasure with no boundary.
    IndexKeys,
    /// The view's own enumerable entries: `(index-as-string, element)` pairs.
    ///
    /// The `Object.entries(view)` form of [`Self::IndexKeys`] and
    /// [`Self::Elements`], as one op so the two halves of a pair cannot be
    /// decoded by two different rules.
    IndexEntries,
}

impl ByteArrayOp {
    /// The op's snake-case name, as the HIR and MIR dumps print it.
    ///
    /// Shared by both formatters so a new arm cannot be spelled two ways in the
    /// two golden dumps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Length => "length",
            Self::ByteLength => "byte_length",
            Self::ByteOffset => "byte_offset",
            Self::Buffer => "buffer",
            Self::Subarray => "subarray",
            Self::Slice => "slice",
            Self::Set => "set",
            Self::Fill => "fill",
            Self::Elements => "elements",
            Self::IndexKeys => "index_keys",
            Self::IndexEntries => "index_entries",
        }
    }
}

/// An operation of `AbortController` or `AbortSignal`.
///
/// The methods of an instance take it as their first argument. Its properties
/// (`signal`, `aborted`, `reason`) are ordinary reads (`smelt_stdlib::host_data_property`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbortOp {
    /// `new AbortController()`.
    Controller,
    /// `controller.abort(reason?)`.
    Fire,
    /// `AbortSignal.abort(reason?)`: a signal that is already aborted.
    Aborted,
    /// `AbortSignal.timeout(ms)`: a signal that aborts after `ms`, with the
    /// spec's `TimeoutError` reason.
    Timeout,
    /// `AbortSignal.any(signals)`: a signal that aborts when the first of them does.
    Any,
    /// `signal.addEventListener(kind, listener)`.
    Listen,
    /// `signal.removeEventListener(kind, listener)`.
    Unlisten,
    /// `signal.dispatchEvent(event)`.
    Dispatch,
    /// `signal.throwIfAborted()`: throws the reason itself.
    Check,
}

/// A directly lowered `WebCrypto` member.
///
/// The three keyless members of the `crypto` global. There is no receiver
/// operand for any of them: `crypto` is a namespace object with no state a
/// program can observe, so the call takes only its arguments — the same shape
/// `Date.now()` and `Math.random()` already have. The key-taking members of
/// `SubtleCrypto` are deliberately absent; see `CRYPTO_KEY_REASON` in
/// `smelt_stdlib::host_modules` for why they stay declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CryptoOp {
    /// `crypto.randomUUID()`: a fresh v4 UUID in the spec's lowercase
    /// hyphenated form.
    RandomUuid,
    /// `crypto.getRandomValues(view)`: fill the view with random bytes.
    ///
    /// The spec fills the argument IN PLACE and returns that same object, so
    /// the argument is a mutable place rather than a value: `filled === buffer`
    /// is `true` in the source and has to stay true in the generated Rust.
    GetRandomValues,
    /// `crypto.subtle.digest(algorithm, data)`: hash the bytes. Async.
    ///
    /// The algorithm is a run-time STRING (or an object with a `name`), not a
    /// type, so one call site can name any of SHA-1/256/384/512 and the digest
    /// width is only known when it runs. That is why the result is a byte value
    /// rather than a fixed-size one, and why the emitted match carries every
    /// supported algorithm.
    Digest,
    /// `crypto.subtle.importKey(format, keyData, algorithm, extractable,
    /// usages)`. Async. Arguments, normalized by the frontend: the format
    /// string, the key bytes, the algorithm name, the hash name (the
    /// algorithm's `hash`), whether the key is extractable, and the usages
    /// list. Answers a `CryptoKey`.
    ImportKey,
    /// `crypto.subtle.sign(algorithm, key, data)`. Async. Arguments: the
    /// algorithm name, the key, the bytes. Answers an `ArrayBuffer`.
    Sign,
    /// `crypto.subtle.verify(algorithm, key, signature, data)`. Async.
    /// Arguments: the algorithm name, the key, the signature bytes, the data
    /// bytes. Answers a boolean.
    Verify,
}

/// A directly lowered WHATWG `FormData` member.
///
/// The same shape as [`UrlSearchParamsOp`] — a pair list's read, mutation and
/// projection surface — with the spec's two differences carried in the types
/// rather than here: names are case-SENSITIVE, and an entry's VALUE is
/// `string | File`, so `Get` answers an optional union and `GetAll` a list of
/// unions where the params type answers strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FormDataOp {
    /// `get(name)`: the first value for a name, or `null`.
    Get,
    /// `getAll(name)`: every value for a name, in order.
    GetAll,
    /// `has(name)`.
    Has,
    /// `set(name, value, filename?)`: replace the first entry and drop the rest.
    Set,
    /// `append(name, value, filename?)`.
    Append,
    /// `delete(name)`: remove every entry for a name.
    Delete,
    /// `keys()`: names in insertion order, one per ENTRY (a duplicated name
    /// appears once per entry, as the spec's iterator does).
    Keys,
    /// `values()`: values in insertion order.
    Values,
    /// `entries()`: name/value pairs in insertion order.
    Entries,
    /// `forEach(callback)`: the callback receives `(value, name)`.
    ForEach,
}

/// A directly lowered WHATWG `Blob`/`File` member.
///
/// One enum for both spellings, because a `File` IS a `Blob` and shares its
/// whole surface; the two `File`-only data properties are variants here rather
/// than a separate enum, and reading one off a plain `Blob` is refused at
/// lowering where the receiver's type is still known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlobOp {
    /// `size`: the byte count.
    Size,
    /// `type`: the MIME type, `""` when none was supplied.
    Type,
    /// `name`: the file name (`File` only).
    Name,
    /// `lastModified`: the modification time in epoch milliseconds
    /// (`File` only).
    LastModified,
    /// `text()`: the bytes decoded as UTF-8. Async.
    Text,
    /// `arrayBuffer()`: the bytes as an `ArrayBuffer`. Async.
    ArrayBuffer,
    /// `bytes()`: the bytes as a `Uint8Array`. Async.
    Bytes,
    /// `slice(start?, end?, contentType?)`: a new blob over a byte range.
    ///
    /// Not async, and not a `File`: the spec's `slice` always answers a `Blob`,
    /// so slicing a file drops its name.
    Slice,
}

/// A directly lowered local-time `Date` component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DatePart {
    /// Calendar year.
    FullYear,
    /// Zero-based month.
    Month,
    /// One-based day of month.
    Date,
    /// Zero-based day of week, starting on Sunday.
    Day,
    /// Hour of day.
    Hour,
    /// Minute of hour.
    Minute,
    /// Second of minute.
    Second,
    /// Millisecond of second.
    Millisecond,
}

/// The time zone a `Date` component is read or written in.
///
/// JavaScript's local-time methods (`getHours`, `setDate`, `new Date(y, m)`)
/// work in the Date's time zone, or in the process time zone (`TZ`) by default.
/// The UTC methods (`getUTCHours`, `Date.UTC`) always use UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DateZone {
    /// The receiver's local zone, or the process zone by default.
    Local,
    /// Coordinated Universal Time.
    Utc,
}

impl DateZone {
    /// The suffix the IR dump spells after the op name (`""` for local time,
    /// so a local op prints as it always did).
    #[must_use]
    pub const fn op_suffix(self) -> &'static str {
        match self {
            Self::Local => "",
            Self::Utc => "_utc",
        }
    }
}

/// The half of an accessor property a function is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccessorHalf {
    /// `get x() {..}`.
    Get,
    /// `set x(value) {..}`.
    Set,
}

impl std::fmt::Display for AccessorHalf {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Get => "get",
            Self::Set => "set",
        })
    }
}

/// An object integrity operation (ECMA-262 `SetIntegrityLevel`,
/// `TestIntegrityLevel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntegrityOp {
    /// `Object.preventExtensions(o)`: no property can be added.
    PreventExtensions,
    /// `Object.seal(o)`: nor deleted.
    Seal,
    /// `Object.freeze(o)`: nor written.
    Freeze,
    /// `Object.isExtensible(o)`.
    IsExtensible,
    /// `Object.isSealed(o)`.
    IsSealed,
    /// `Object.isFrozen(o)`.
    IsFrozen,
}

impl IntegrityOp {
    /// What the function `name` of `Object` does, if it is one of these.
    #[must_use]
    pub fn of_object_function(name: &str) -> Option<Self> {
        Some(match name {
            "preventExtensions" => Self::PreventExtensions,
            "seal" => Self::Seal,
            "freeze" => Self::Freeze,
            "isExtensible" => Self::IsExtensible,
            "isSealed" => Self::IsSealed,
            "isFrozen" => Self::IsFrozen,
            _ => return None,
        })
    }

    /// Whether it asks for the level instead of setting it.
    #[must_use]
    pub const fn is_test(self) -> bool {
        matches!(self, Self::IsExtensible | Self::IsSealed | Self::IsFrozen)
    }

    /// The level `Object.preventExtensions`/`seal`/`freeze` set (1, 2, 3), or the
    /// test an `is*` query runs (0, 1, 2): the runtime's `smelt_integrity_*` encoding.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::IsExtensible => 0,
            Self::PreventExtensions | Self::IsSealed => 1,
            Self::Seal | Self::IsFrozen => 2,
            Self::Freeze => 3,
        }
    }
}

/// A change of an object's properties, which its integrity level may refuse
/// (`ObjectIntegrityGuard`). Each names the operands it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum PropertyChange {
    /// `o[key] = v`, of the key: a write, or a new property where there is none.
    Write,
    /// A class body declares the field `key`, of the key: the instance gets a new
    /// property.
    Define,
    /// [`Self::Define`] of a field that a class it extends declares too: the instance has
    /// the property already.
    Redefine,
    /// `delete o[key]`, of the key.
    Delete,
    /// `xs.push(..)` of this many items, and of the items of each list operand.
    Push(usize),
    /// `xs.unshift(..)`, with the items of [`Self::Push`].
    Unshift(usize),
    /// `xs.pop()`.
    Pop,
    /// `xs.shift()`.
    Shift,
    /// `xs.splice(start, count, ..)`, of the start and the count, then with the items
    /// of [`Self::Push`].
    Splice(usize),
    /// `xs.sort()` and `xs.reverse()`.
    Reorder,
    /// `xs.fill(v, start, end)`, of the start and the end.
    Fill,
    /// `xs.copyWithin(target, start, end)`, of the three.
    CopyWithin,
    /// `xs.length = n`, of the new length.
    Resize,
}

/// How a directive of a `console` format writes the argument it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsoleDirective {
    /// `%s`: a string or number as the console prints it, an object that has a
    /// `toString` of its own by calling it, any other drawn one level deep.
    Text,
    /// `%d`: `Number(value)`.
    Number,
    /// `%i`: `parseInt(value)`.
    Integer,
    /// `%f`: `parseFloat(value)`.
    Float,
    /// `%j`: `JSON.stringify(value)`.
    Json,
    /// `%O`: `util.inspect(value)`.
    Object,
    /// `%o`: `util.inspect(value)` four levels deep, with hidden properties.
    Hidden,
}

impl ConsoleDirective {
    /// The directive a format spells with `letter` after its `%`.
    #[must_use]
    pub const fn of_letter(letter: char) -> Option<Self> {
        Some(match letter {
            's' => Self::Text,
            'd' => Self::Number,
            'i' => Self::Integer,
            'f' => Self::Float,
            'j' => Self::Json,
            'O' => Self::Object,
            'o' => Self::Hidden,
            _ => return None,
        })
    }

    /// The letter a format spells it with.
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            Self::Text => 's',
            Self::Number => 'd',
            Self::Integer => 'i',
            Self::Float => 'f',
            Self::Json => 'j',
            Self::Object => 'O',
            Self::Hidden => 'o',
        }
    }
}

/// Which local-time string method a `DateToString` renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DateStringStyle {
    /// `toString()`: `Mon Jan 15 2024 10:30:45 GMT-0500 (Eastern Standard Time)`.
    Full,
    /// `toDateString()`: `Mon Jan 15 2024`.
    Date,
    /// `toTimeString()`: `10:30:45 GMT-0500 (Eastern Standard Time)`.
    Time,
    /// `toLocaleString()` in `en-US`: `1/15/2024, 10:30:45 AM`.
    LocaleFull,
    /// `toLocaleDateString()` in `en-US`: `1/15/2024`.
    LocaleDate,
    /// `toLocaleTimeString()` in `en-US`: `10:30:45 AM`.
    LocaleTime,
}

impl DateStringStyle {
    /// The suffix the IR dump spells after the op name (`""` for `toString`).
    #[must_use]
    pub const fn op_suffix(self) -> &'static str {
        match self {
            Self::Full => "",
            Self::Date => "_date",
            Self::Time => "_time",
            Self::LocaleFull => "_locale",
            Self::LocaleDate => "_locale_date",
            Self::LocaleTime => "_locale_time",
        }
    }
}

/// A WHATWG URL component: one getter (and, except `Origin`, one setter) of
/// the `URL` class.
///
/// Every variant is spelled the way the WHATWG URL Standard's API section
/// defines it, so the runtime reads and writes it through `url::quirks`, the
/// `url` crate's implementation of exactly those accessors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UrlField {
    /// Full URL text.
    Href,
    /// URL scheme/protocol including the trailing colon.
    Protocol,
    /// Username of the URL's credentials, or the empty string.
    Username,
    /// Password of the URL's credentials, or the empty string.
    Password,
    /// Host, including port when present.
    Host,
    /// Origin, including protocol and host. Read-only.
    Origin,
    /// Hostname without port.
    Hostname,
    /// Port as text, or the empty string for the scheme's default port.
    Port,
    /// Path component.
    Pathname,
    /// Query component including a leading `?` when present.
    Search,
    /// Fragment component including a leading `#` when present.
    Hash,
}

impl UrlField {
    /// The component named by a `URL` property spelling, if it is one.
    #[must_use]
    pub fn from_property(name: &str) -> Option<Self> {
        Some(match name {
            "href" => Self::Href,
            "protocol" => Self::Protocol,
            "username" => Self::Username,
            "password" => Self::Password,
            "host" => Self::Host,
            "origin" => Self::Origin,
            "hostname" => Self::Hostname,
            "port" => Self::Port,
            "pathname" => Self::Pathname,
            "search" => Self::Search,
            "hash" => Self::Hash,
            _ => return None,
        })
    }

    /// Whether the WHATWG `URL` class gives this component a setter.
    ///
    /// Only `origin` is a getter alone.
    #[must_use]
    pub const fn is_settable(self) -> bool {
        !matches!(self, Self::Origin)
    }
}

/// A directly lowered operation on a concrete WHATWG `URL` value.
///
/// A `URL` is a mutable reference object: `url.pathname = '/x'` changes the
/// value every alias of it observes, and `url.searchParams` is a live view whose
/// mutations rewrite the URL's query. The components are therefore operations
/// on a runtime value, not fields of a struct, the same way the
/// `res.statusCode` read and write are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UrlOp {
    /// Read a component. `toString()` and `toJSON()` read `Href`.
    Get(UrlField),
    /// Write a settable component from one string argument.
    Set(UrlField),
    /// `searchParams`: the URL's live `URLSearchParams`.
    SearchParams,
}

/// The store of one Python memoized function (`@functools.cache`,
/// `@functools.lru_cache`), named by the three `PyMemo*` operations that read
/// and fill it.
///
/// A memoized function owns exactly one store, a module-level cell keyed by
/// the function's argument values and holding its results, so the operations
/// carry the store's identity and bound rather than a value: no source value
/// ever denotes the cache itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PyMemoCache {
    /// The memoized function's qualified source name (`module.function`),
    /// unique in the crate; codegen derives the store's static name from it.
    pub function: String,
    /// `Some(n)`: `lru_cache(maxsize=n)`, which keeps the `n` most recently
    /// used results (`n > 0`). `None`: `cache` / `lru_cache(maxsize=None)`,
    /// which keeps every result.
    pub capacity: Option<u64>,
}

/// A directly lowered dictionary projection operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DictProjectionOp {
    /// Build a dictionary from key-value entry arrays.
    FromEntries,
    /// Project dictionary keys.
    Keys,
    /// Project every own key, string keys first and then symbol keys.
    ///
    /// `Reflect.ownKeys`, whose declared result is `(string | symbol)[]`: unlike
    /// [`DictProjectionOp::Keys`] it reports symbol-keyed properties too, so its
    /// element type is the erased carrier rather than `String`.
    OwnKeys,
    /// The string keys an untyped value has of its own, enumerable or not
    /// (`Object.getOwnPropertyNames`).
    OwnNames,
    /// Project keys for JavaScript `for...in` iteration.
    ForInKeys,
    /// Project dictionary symbol keys.
    Symbols,
    /// Project dictionary values.
    Values,
    /// Project dictionary key-value entries.
    Entries,
}

/// A directly lowered list search operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListSearchOp {
    /// Find the first matching item.
    Find,
    /// Find the last matching item.
    RFind,
}

/// A directly lowered callback-heavy list operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListCallbackOp {
    /// Transform each item into a new list.
    Map,
    /// Keep items where the callback returns true.
    Filter,
    /// Return the first item where the callback returns true.
    Find,
    /// Return the first index where the callback returns true, or -1.
    FindIndex,
    /// Return the last item where the callback returns true.
    FindLast,
    /// Return the last index where the callback returns true, or -1.
    FindLastIndex,
    /// Return true if any item satisfies the callback.
    Some,
    /// Return true if every item satisfies the callback.
    Every,
    /// Evaluate the callback for each item and return `None`.
    ForEach,
    /// Transform each item into a list and flatten one level.
    FlatMap,
}

/// Which elements a walk over a list reaches when the code it calls changes
/// that list.
///
/// Both read an element when its turn comes; they differ in where they stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListWalk {
    /// A JavaScript array method (`xs.map(f)`): the length is read once, at the
    /// start, so an element added meanwhile is not visited.
    Method,
    /// An iterator (`Array.from(xs, f)`, Python's `map`, `filter` and
    /// comprehensions): it goes on while there is an element at the next
    /// index, so an element added meanwhile is visited.
    Iterator,
}

/// How a merge of records (`ExprKind::DictAssign`) writes what it copies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecordMerge {
    /// An object literal with a spread, `{ ...a, b, ...c }`: every property is
    /// defined on the new object, replacing one of the same name.
    Literal {
        /// The positions in `sources` of the literal's own properties. They
        /// are defined as written, an accessor included. Any other source is a
        /// spread, which reads its properties: a getter's value is copied.
        own: Vec<usize>,
    },
    /// `Object.assign(target, a, b)`, and a merge of Python dictionaries: every
    /// source is read, and each value is written to the target as an
    /// assignment writes it, through a setter the target has.
    Assign,
}

impl std::fmt::Display for RecordMerge {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Literal { own } => {
                let own: Vec<_> = own.iter().map(ToString::to_string).collect();
                write!(formatter, "literal with own [{}]", own.join(", "))
            }
            Self::Assign => formatter.write_str("assign"),
        }
    }
}

/// A directly lowered list projection operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListProjectionOp {
    /// Project numeric array indexes.
    Keys,
    /// Project array values as a shallow copy.
    Values,
    /// Project index-value entries.
    Entries,
}
