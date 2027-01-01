# Python `collections` containers and `typing.NamedTuple`

## What a hand port would write

| Python | Generated Rust |
| --- | --- |
| `deque[T]` | `SmeltPyDeque<T>`: a shared `VecDeque<T>` plus an optional bound |
| `Counter[K]` | `SmeltPyCounter<K>`: a shared `IndexMap<K, SmeltPyInt>` |
| `defaultdict[K, V]` | `SmeltPyDefaultDict<K, V>`: a shared `IndexMap<K, V>` plus the stored factory |
| `OrderedDict[K, V]` | `SmeltPyOrderedDict<K, V>`: a shared `IndexMap<K, V>` |
| `class P(NamedTuple)` | a struct with one typed field per position (the frozen-dataclass lowering) |

Every element, key and value type is the one the source proves, so none of these values is
erased. The containers have Python's reference semantics (`b = a; b.append(x)` changes `a`), so
each is an `Rc<RefCell<..>>` handle, as `SmeltList` and `SmeltPrimSet` are; `.copy()`, `c1 + c2`
and the like build a new store.

## Layers

* **Frontend** (`crates/smelt-frontend-py/src/lowering/stdlib_py_collections.rs`,
  `named_tuple.rs`): resolves the classes by binding (`collections.deque`, `from collections import
  Counter`, `typing.Deque`, ...), types every operand against the container's type arguments, and
  lowers each operation to `PyCollectionNew` / `PyCollectionOp`. Iteration, `len`, `in`, truth,
  `==`, `print`/`repr`, subscripts, `del` and augmented assignment all go through the same table.
* **HIR/MIR** (`crates/smelt-hir/src/expr/py_collection_ops.rs`, two op-table entries): a variant
  names the runtime method and its calling convention (which operand is borrowed, whether it can
  raise, whether it changes the container).
* **Stdlib registry** (`StdlibClass::PyDeque`, ...): the reserved class names
  (`__SmeltPyDeque`, ...) the backend recognizes.
* **Backend** (`crates/smelt-codegen-rust/src/emitter/py_collections.rs`): one method call per op.
* **Runtime** (`crates/smelt-runtime/src/runtime/py_collections.rs`): the four types, with
  `CPython`'s error messages and `repr`s, behind the `py_collections` gate.

## Requirements the parity fixture pins (`collections_basics.py`)

* a `defaultdict` read of a missing key inserts and returns the factory's value; `.get` and `in`
  never insert;
* a `Counter` read of a missing key is `0` and does not insert; `most_common`, `repr` and
  `elements` use `CPython`'s orders (count descending, ties in insertion order);
* a bounded `deque` drops from the opposite end; `rotate` follows the sign convention;
* `OrderedDict.move_to_end`/`popitem(last=)` act on either end; equality between two is
  order-sensitive;
* a named tuple's `p[i]` (constant `i`), unpacking, `len`, `_replace` and `_asdict` answer what the
  tuple answers, each position keeping its declared type.

## Refused, with a diagnostic

* a container built without element types from its context (`q = deque()`): annotate the target;
* a container annotation without type arguments (`x: deque = ...`);
* `collections.namedtuple(...)`, whose fields have no types: declare a `typing.NamedTuple` class;
* a `defaultdict` factory that can raise, a deque slice (a `TypeError` in `CPython`), a named tuple
  indexed by a non-constant position (its positions have different types).

A `defaultdict` whose factory is a lambda or a function prints `<function <lambda>>` /
`<function f>` where `CPython` adds the function's address, which no port can reproduce.

## What an abstract collection holds

`items: Iterable[int]` says how a value is used, not what it is. Written by hand, the field of
`Holder([1])` and `Holder({2})` is an enum of the two, and that of a class only ever given a
`list[int]` is that list.

`crates/smelt-py-types/src/slots.rs` finds the types. A parameter, an attribute, a name and a result
are places; what each is given is an edge, and the types that reach a place are its type, in the
order the program writes them. The checker gives `Iterable[int]` back for `self.items = items`, so
its type alone does not say. The graph uses ty's definitions and runs before anything is lowered.

* The items of a container are a place of their own (`groups: dict[str, Iterable[int]]`). Whoever has
  the dictionary can put a value in it, so its items are one place with those of every place the
  dictionary goes to or comes from.
* An override shares its places with what it overrides, and a class with the protocols it
  implements. In a class with type parameters the enum carries them.
* A parameter of a function has the type of each call: the function is copied for it.

These keep the container that the annotation stands for (`list`, `set` or `dict`). A value of
another type is refused, or raises where it is stored:

* a place that a value of no known type reaches: what an `Any`, an untyped call, `*args` or a function
  used as a value gives;
* a place whose type would hold itself: `self.items = [self.items]`;
* an annotation with two abstract collections (`Iterable[int] | Mapping[str, int]`), and an alias of
  one (`type Items = Iterable[int]`).

In a class with type parameters a `range` or a `str` given for `Iterable[T]` is a list of its items.
