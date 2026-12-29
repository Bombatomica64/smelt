# Where a generated program differs from CPython

A Python program must print what `python3` prints. This page lists the exceptions the project owner decided on, and
apart from them the known limits of the current version. A difference that is not listed here is a bug.

## Decisions

### An `int` or a `bool` where a `float` is declared

Decided on 2026-12-22.

```python
def show(x: float) -> None:
    print(x)

show(3)      # CPython: 3       generated: 3.0
show(True)   # CPython: True    generated: 1.0
```

Python's type checkers accept an `int` for a declared `float`, and CPython keeps the `int`. The generated program stores
the `f64` the value equals, as a port written by hand would: a parameter, a variable, a field, or an item of a list,
dictionary, set or tuple declared `float` is an `f64`.

- The numbers are equal, so comparisons and arithmetic give the same result. The text differs (`3.0`), and so does a test
  of the class where the value went through a container or a `Callable`. A slot for one `float` that the program asks
  with `isinstance(x, int)`, `type(x)` or `match` keeps the `int`.
- An `int` too large for a `float` raises `OverflowError: int too large to convert to float` where it is stored, as
  `float(n)` does. CPython raises it where the value first meets a `float`, or never.
- An `int` past 2**53 rounds to the nearest `float`, as `float(n)` does.
- A type parameter that a call gives an `int` and a `float` is `float`: with `def pair(a: T, b: T) -> list[T]`,
  `pair(1, 2.5)` is `[1.0, 2.5]`.
- A union goes in arm by arm: the `int` of an `int | str` in a slot for `float | str` is the `float`, the `str` itself.
- A slot that names `int` (`int | float`) takes the `int` itself, and an unannotated `[1, 2.5]` keeps its `1`.

Fixtures: `int_in_a_float_slot`, `int_in_a_float_union`. A `.stdout` is what the generated program prints and a `.cpython.stdout` what
`python3` prints.

## Limits of the current version

Nobody decided to keep these: each is a place the compiler does not follow CPython yet.

### A member of a `StrEnum` in a container or behind a `Callable`

Listed on 2026-12-28. Such a member prints as its value. Fixture: `enum_member_in_a_container`.

```python
def first(names: list[str]) -> bool:
    return isinstance(names[0], Color)

first([Color.RED])   # CPython: True    generated: False
```

A member of a `StrEnum` is a `str`, and a `str` is a Rust `String`, which has no class. A slot for one value that the
program asks about is therefore declared as what it holds: `value: str` becomes `str | Color`, and `isinstance`, `repr`,
`type` and `is` answer as in CPython. That covers parameters, `*args` and `**kwargs`, answers, variables, attributes,
properties, and the fields of a dataclass or a `NamedTuple`.

These places keep the text of the member and lose its class:

- an item of a `list[str]`, a `set[str]`, a `tuple[str, ...]`, a `tuple[str, int]` or a `deque[str]`;
- a key and a value of a dictionary: `dict[str, int]`, `dict[int, str]`;
- an argument given through a `Callable[[str], bool]`, and the answer of a `Callable[[], str]`;
- a variable that an unpacking first gives a text (`a, b = "x", 1`) and an assignment then a member.

The text is the same, so `==`, `in`, `print(name)`, sorting and lookups give the same result. `repr` and the text of the
container differ (`['red']`, not `[<Color.RED: 'red'>]`), and `isinstance(name, Color)` is `False`. A container declared
with the class, `list[Color]` or `list[str | Color]`, keeps the members. A member of an `IntEnum` is not affected: an
`int` keeps it everywhere.

### A dictionary read into a `TypedDict` from a value of no static type

Listed on 2026-12-29. Fixture: `typed_dict_as_object` for what does agree.

```python
raw: Any = json.loads('{"id": 1}')
row: Row = raw
row["id"] = 2
print(raw["id"])   # CPython: 2    generated: 1
```

A `TypedDict` is a struct with a field for each key, and a dictionary from `json.loads` is not one. Reading it at the
type makes the struct, so the two are separate from then on. The other way there is one object: a `Row` in an `Any`
slot is changed through both names.

- A dictionary that lacks a required key, or has a value of another type for one, raises `TypeError` where it is read
  at the type. CPython raises `KeyError` at the key, or nothing. Through `Any`, storing such a value, deleting a
  required key and `clear()` raise in the same way.
- A `Row` given to a parameter of type `Mapping` or `dict` is passed as a copy.

### A file in an object that no name holds

Listed on 2026-12-28.

```python
class Log:
    def __init__(self, path: Path) -> None:
        self.file = path.open("w")

    def say(self, text: str) -> None:
        self.file.write(text)

Log(path).say("x")
print(path.read_text())   # CPython: x    generated: an empty text
```

CPython lets an object go when nothing names it, which closes the file it holds and writes what waits. A generated program
does so after the call for a file itself (`open(path, "w").write("x")`, fixture `library_files_let_go`). An object of another
class is let go at the end of the function that made it, so its file is written there. A file closed by `with` or `close`
is written at once in both.

### Values of the library

Listed on 2026-12-28. `Path.parents` prints as a tuple, not as `<PosixPath.parents>`, and a file name that is not UTF-8 has
each wrong byte replaced. An `OSError` the program makes keeps its arguments as
their texts: `e.filename` of `OSError(2, "gone", Path("f"))` is a `str`, and `e.errno` of `OSError("a", "b")`, which is no
number, is `None`.
