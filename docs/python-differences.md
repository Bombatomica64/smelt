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

### A member of a `StrEnum` in a container of a generic class

Listed on 2026-12-28, narrowed on 2026-12-30. Such a member prints as its value. Fixtures:
`enum_members_read_from_a_generic_field`, `enum_members_in_a_generic_dictionary`.

```python
class Box[T]:
    def __init__(self, items: list[T]) -> None:
        self.items = items

box = Box[str]([Color.RED])
print(box.items)   # CPython: [<Color.RED: 'red'>]    generated: ['red']
```

A member of a `StrEnum` is a `str`, and a `str` is a Rust `String`, which has no class. A place that the program asks
about is therefore declared as what it holds: `str` becomes `str | Color` and `list[str]` becomes `list[str | Color]`,
and `isinstance`, `repr`, `type` and `is` answer as in CPython.

A class with a type parameter does not say where a `list[T]` of it goes.

A container is shared by every place it goes to, so all of them must have one type. The compiler checks that on the
finished program. Where two places disagree, as with the `list[str]` and the `list[T]` above, the containers of the whole program keep the text
of that class alone; a container is never copied for it. A place for one value keeps the member either way.

The text is the same, so `==`, `in`, `print(name)`, sorting and lookups give the same result. `repr` and the text of the
container differ, and `isinstance(name, Color)` is `False`. A container declared with the class, `list[str | Color]`,
keeps the members. A member of an `IntEnum` is not affected: an `int` keeps it everywhere.

### A dictionary with no static type that is also a `TypedDict`

Listed on 2026-12-29. Fixture: `typed_dict_raises_early`; `typed_dict_same_dictionary` for what agrees.

```python
raw: Any = json.loads('{"id": 1}')
row: Row = raw         # CPython accepts anything here
row["id"] = 2
print(raw["id"])       # 2 in both: one dictionary under two names
raw["id"] = "text"     # CPython: stored    generated: TypeError
```

A `TypedDict` is a struct with a field for each key, so its entries have the declared types at all times. A dictionary
read at the type is the same object, as in CPython, but what does not fit raises earlier:

- a required key that is missing raises `KeyError` with the key where the dictionary is read at the type, not at the
  first use of the key. A value of another type raises `TypeError` there. CPython raises nothing, or something else later;
- while a name of the type holds the dictionary, storing a value of another type for a declared key, removing a required
  key and `clear()` raise `TypeError` through any other name. The dictionary is left as it was;
- a dictionary that one name holds as a `Row` cannot be read as a second `TypedDict`: that raises `TypeError`, which names both.

### A key of another type in a typed dictionary

Listed on 2027-01-01. Fixture: `untyped_keys_of_another_type`.

```python
def index(key: Any) -> dict[str, int]:
    out: dict[str, int] = {}
    out[key] = 1   # TypeError: expected str, got int
    return out

index(5)           # CPython: {5: 1}
```

A `dict[str, int]` has `str` keys only, and a `set[str]` `str` items only, so storing another value through an `Any`
raises, as in every typed slot. Looking for one is as in CPython: `in` is `False`, `get` and `pop` give the default, and
`d[key]` and `del d[key]` raise `KeyError`.

### An attribute stored on a value of type `Any`

Listed on 2026-12-31. Fixture: `untyped_attributes_of_another_type`.

The class says which attributes an instance has and of which type, and its fields have
those types. A store by a value of type `Any` that does not fit raises, where `CPython`
keeps what it is given:

```python
class P:
    def __init__(self, n: int) -> None:
        self.n = n

a: Any = P(1)
a.other = 3   # AttributeError: 'P' object has no attribute 'other' and no __dict__ for setting new attributes
a.n = "text"  # TypeError: expected int, got str
```

The first is what `CPython` does for a class with `__slots__`. A program that declares the
attribute, or its type as a union, stores it.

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
each wrong byte replaced. The `filename` of an error that `shutil.rmtree(path)` raises, or that the program makes with a
`Path` (`OSError(2, "gone", Path("f"))`), is a `str`, where CPython gives back the `Path`. `e.errno` of `OSError("a", "b")`,
which is no number, is `None`.

A positional argument of `argparse` with `nargs="*"`, `type=int` and a text as its default (`default="6"`) holds `6` when
the command line gives it no word. CPython runs `type` on a default that is a text everywhere but there, and leaves `'6'`.

`stdout` or `stderr` of a finished process (`subprocess.run`) that the call did not capture raises a `TypeError` when the
program reads it. CPython answers `None`.

A pattern of `re` names a character (`\N{EM DASH}`) by a name the program has whole: in a `\N{...}` of one of its texts,
or as a text of its own that is put into an open `\N{`. Any other name, such as one from a file, raises a
`re.PatternError`: a generated program does not hold the names of all of Unicode. One pattern may not refer to groups in
either case both with `re.ASCII` and without it (`(?i)(a)(?a:\1)`). Where a part that can be empty is repeated without a
limit, a group may tell the last text it took and not the empty one after it (`(x*)*`), and a lazy part may take more
(`(?:.??)*b` on `abab` ends at 4, in CPython at 2).

A flag of `re` held in an `int` (`def f(flags: int)`) prints as its number, `2`. CPython prints `re.IGNORECASE`.
