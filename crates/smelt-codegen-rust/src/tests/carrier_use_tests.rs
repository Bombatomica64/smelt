//! What a body may do to a value of a type parameter without the erased
//! runtime (`emitter::carrier_use`).
//!
//! The pass answers before anything is written, and nothing is written again:
//! a use it lets pass that needs the runtime refuses the program. So each
//! operation it lets pass has a small program here for every operand that can
//! hold a value of a type parameter, in each language that has the operation.
//! Emitting the program is the check: the emitter asks for the runtime where it
//! uses it, and the finished text of a program without one is searched for it.

use std::collections::{BTreeMap, BTreeSet};

use smelt_mir::{Callee, Operand, Place, Rvalue, Statement, Terminator};

use super::typed_operations::{
    PYTHON, PYTHON_PROGRAMS, PYTHON_UNIONS, TYPESCRIPT, TYPESCRIPT_PROGRAMS,
};
use super::*;
use crate::emitter::plan::PlannedContext;
use crate::{SettledProgram, emit_source};

/// The languages a program here is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// TypeScript.
    Ts,
    /// Python.
    Py,
}

/// Programs whose generic bodies need no erased runtime.
const TYPED: &[(Source, &str)] = &[
    // The class of an arm says what its `__eq__` answers for another arm, both as
    // Python values.
    (
        Source::Py,
        r"
class Any:
    def __eq__(self, other: object) -> bool:
        return True


class Stone:
    pass


def same(one: Any | Stone, other: Any | Stone) -> bool:
    return one == other


print(same(Stone(), Any()))
",
    ),
    // So does the class of a part of an arm.
    (
        Source::Py,
        r"
class Metre:
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Foot)


class Foot:
    pass


def same(one: list[Metre] | list[Foot], other: list[Metre] | list[Foot]) -> bool:
    return one == other


print(same([Metre()], [Foot()]))
",
    ),
    (
        Source::Py,
        r"
class Metre:
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Foot)


class Foot:
    pass


def same(
    one: list[Metre | None] | list[Foot | None],
    other: list[Metre | None] | list[Foot | None],
) -> bool:
    return one == other


print(same([Metre()], [Foot()]))
",
    ),
    (
        Source::Py,
        r"
from typing import NamedTuple


class Metre:
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Foot)


class Foot:
    pass


class Tall(NamedTuple):
    height: Metre


class Wide(NamedTuple):
    width: Foot


def same(one: Tall | Wide, other: Tall | Wide) -> bool:
    return one == other


print(same(Tall(Metre()), Wide(Foot())))
",
    ),
    // Moves, and the two outcomes of a branch.
    (
        Source::Ts,
        r"
export function pick<T>(one: T, other: T, first: boolean): T {
  let held = other;
  if (first) { held = one; }
  return held;
}
console.log(pick('a', 'b', true), pick(1, 2, false));
",
    ),
    (
        Source::Py,
        r"
def pick[T](one: T, other: T, first: bool) -> T:
    held = other
    if first:
        held = one
    return held


print(pick('a', 'b', True), pick(1, 2, False))
",
    ),
    // A list: made, filled, copied, joined, counted, walked, and given on.
    (
        Source::Ts,
        r"
class Bag<T> {
  items: T[] = [];
  add(item: T): void { this.items.push(item); }
  size(): number { return this.items.length; }
  all(): T[] { return [...this.items]; }
}
export function both<T>(left: T[], right: T[]): T[] { return left.concat(right); }
export function pair<T>(one: T, other: T): T[] { return [one, other]; }
export function visit<T>(items: T[], each: (item: T) => void): void {
  for (const item of items) { each(item); }
}
const bag = new Bag<string>();
bag.add('a');
console.log(bag.size(), both(bag.all(), pair('b', 'c')).length);
visit(bag.all(), (item) => { console.log(item); });
",
    ),
    (
        Source::Py,
        r"
class Bag[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def add(self, item: T) -> None:
        self.items.append(item)

    def size(self) -> int:
        return len(self.items)

    def all(self) -> list[T]:
        return self.items.copy()


def both[T](left: list[T], right: list[T]) -> list[T]:
    return left + right


def pair[T](one: T, other: T) -> list[T]:
    return [one, other]


def at[T](items: list[T], index: int) -> T:
    return items[index]


def replace[T](items: list[T], other: list[T]) -> None:
    items[0:1] = other


def copies[T](items: list[T]) -> list[T]:
    return [item for item in items]


bag: Bag[str] = Bag()
bag.add('a')
kept = both(bag.all(), pair('b', 'c'))
replace(kept, ['d', 'e'])
print(bag.size(), kept, at(kept, 1), copies(kept))
",
    ),
    // A tuple, by its parts.
    (
        Source::Ts,
        r"
export function paired<A, B>(one: A, other: B): [A, B] { return [one, other]; }
export function swapped<A, B>(pair: [A, B]): [B, A] { return [pair[1], pair[0]]; }
console.log(swapped(paired('a', 1))[0]);
",
    ),
    (
        Source::Py,
        r"
def paired[A, B](one: A, other: B) -> tuple[A, B]:
    return (one, other)


def swapped[A, B](pair: tuple[A, B]) -> tuple[B, A]:
    return (pair[1], pair[0])


print(swapped(paired('a', 1)))
",
    ),
    // A record and an instance, by their properties.
    (
        Source::Ts,
        r"
interface Held<T> { value: T; label: string }
class Cell<T> {
  value: T;
  constructor(value: T) { this.value = value; }
  get(): T { return this.value; }
  set(next: T): T { const old = this.value; this.value = next; return old; }
}
export function hold<T>(value: T, label: string): Held<T> { return { value, label }; }
export function relabel<T>(held: Held<T>, label: string): Held<T> { held.label = label; return held; }
const cell = new Cell(hold('a', 'x'));
console.log(cell.set(relabel(hold('b', 'y'), 'z')).value, cell.get().label);
",
    ),
    (
        Source::Py,
        r"
class Cell[T]:
    def __init__(self, value: T) -> None:
        self.value = value

    def get(self) -> T:
        return self.value

    def set(self, value: T) -> T:
        old = self.value
        self.value = value
        return old


cell = Cell('a')
print(cell.set('b'), cell.get())
",
    ),
    // A record copied as another one.
    (
        Source::Ts,
        r"
interface Wide<T> { held: T; count: number }
interface Narrow<T> { held: T; count: number; note?: string }
export function narrowed<T>(wide: Wide<T>): Narrow<T> { return wide; }
const wide: Wide<string> = { held: 'a', count: 1 };
console.log(narrowed<string>(wide).held);
",
    ),
    // A map by its keys.
    (
        Source::Ts,
        r"
export function table<T>(key: string, value: T): Record<string, T> { return { [key]: value }; }
export function names<T>(held: Record<string, T>): string[] { return Object.keys(held); }
console.log(names(table('a', 1)).length);
",
    ),
    (
        Source::Py,
        r"
def table[K, V](key: K, value: V) -> dict[K, V]:
    return {key: value}


def read[K, V](held: dict[K, V], key: K) -> V:
    return held[key]


def filled[K, V](held: dict[K, V], key: K, value: V) -> V:
    return held.setdefault(key, value)


def names[K, V](held: dict[K, V]) -> list[K]:
    return [key for key in held]


one = table('a', 1)
print(read(one, 'a'), filled(one, 'b', 2), names(one))
",
    ),
    // Functions: made, called, named, read off a global and given on.
    (
        Source::Ts,
        r"
let made = 0;
export function applied<T, R>(value: T, use: (value: T) => R): R { made += 1; return use(value); }
export function later<T>(value: T): () => T { return () => value; }
export function mapped<T, R>(items: T[], use: (value: T) => R): R[] { return items.map((item) => use(item)); }
export function named<T>(use: (value: T) => T): string { return use.name; }
console.log(applied('a', (text) => text.length), later(2)(), mapped([1, 2], (item) => item + 1).length, made);
console.log(named<number>(function own(value: number): number { return value; }));
",
    ),
    (
        Source::Py,
        r"
from collections.abc import Callable


def applied[T, R](value: T, use: Callable[[T], R]) -> R:
    return use(value)


def later[T](value: T) -> Callable[[], T]:
    return lambda: value


print(applied('a', lambda text: len(text)), later(2)())
",
    ),
    // A value that may be absent.
    (
        Source::Py,
        r"
def first[T](items: list[T]) -> T | None:
    if len(items) > 0:
        return items[0]
    return None


print(first(['a']))
",
    ),
    // Which object two values are.
    (
        Source::Ts,
        r"
class Node<T> {
  value: T;
  next: Node<T> | null = null;
  constructor(value: T) { this.value = value; }
}
export function same<T>(one: Node<T>, other: Node<T>): boolean { return one === other; }
const node = new Node<string>('a');
const other = new Node<string>('a');
console.log(same<string>(node, node), same<string>(node, other));
",
    ),
    // What a type parameter's bound declares.
    (
        Source::Ts,
        r"
interface Named { name: string; greet(other: string): string }
class Person implements Named {
  name: string;
  constructor(name: string) { this.name = name; }
  greet(other: string): string { return `${this.name} ${other}`; }
}
export function shown<T extends Named>(value: T): string { return value.name + value.greet('x'); }
console.log(shown(new Person('a')));
",
    ),
    (
        Source::Py,
        r"
class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def greet(self, other: str) -> str:
        return self.name + other


def shown[T: Named](value: T) -> str:
    value.name = value.name + '!'
    return value.name + value.greet('x')


def greeted(value: Named) -> str:
    return value.greet('y')


def passed[T: Named](value: T) -> str:
    return greeted(value)


print(shown(Named('a')), passed(Named('b')))
",
    ),
    // Python's own questions, which the type argument answers.
    (
        Source::Py,
        r"
def text[T](value: T) -> str:
    return str(value) + repr(value)


def equal[T](one: T, other: T) -> bool:
    return one == other


def held[T](items: list[T], value: T) -> bool:
    return value in items


def where[T](items: list[T], value: T) -> int:
    return items.index(value)


def ordered[T: (int, str)](items: list[T]) -> list[T]:
    return sorted(items)


def largest[T: (int, str)](items: list[T]) -> T:
    return max(items)


print(text(1), equal('a', 'b'), held([1, 2], 2), where([1, 2], 2))
print(ordered([2, 1]), largest(['a', 'b']))
",
    ),
    (
        Source::Py,
        r"
from collections import OrderedDict, deque


def turned[K, V](held: OrderedDict[K, V], key: K) -> OrderedDict[K, V]:
    held.move_to_end(key)
    return held


def queue[T](value: T) -> deque[T]:
    made: deque[T] = deque()
    made.append(value)
    return made


one: OrderedDict[str, int] = OrderedDict()
one['a'] = 1
print(list(turned(one, 'a')), len(queue(1)))
",
    ),
    // A property of a record read by its key, and a getter shared by two
    // records.
    (
        Source::Ts,
        r"
interface HasId { id: number }
export function ids<T extends HasId>(held: Record<string, T>): number[] {
  const found: number[] = [];
  for (const key of Object.keys(held)) { found.push(held[key].id); }
  return found;
}
const held: Record<string, HasId> = { a: { id: 1 } };
console.log(ids<HasId>(held).length);
",
    ),
    (
        Source::Ts,
        r"
interface Box<T> { readonly held: T; n: number }
interface Pack<T> { readonly held: T; n: number; note?: string }
export function repack<T>(box: Box<T>): Pack<T> { return box; }
export function text(n: number): Box<string> {
  const made: Box<string> = { n, get held(): string { return `v${this.n}`; } };
  return made;
}
console.log(repack<string>(text(1)).held);
",
    ),
    // An instance built from its arguments: `Own` has no empty value to start
    // from.
    (
        Source::Ts,
        r"
class Own { name: string; constructor(name: string) { this.name = name; } }
class Gen<T> {
  value: T;
  own: Own;
  constructor(value: T, own: Own) { this.value = value; this.own = own; }
}
const own = new Own('a');
console.log(new Gen<string>('b', own).own.name);
",
    ),
    // Operators a protocol declares.
    (
        Source::Py,
        r"
from typing import Any, Protocol


class Ordered(Protocol):
    def __lt__(self, other: Any, /) -> bool: ...


class Measured(Protocol):
    def __len__(self) -> int: ...


def least[A: Ordered](one: A, other: A) -> A:
    return one if one < other else other


def size[A: Measured](value: A) -> int:
    return len(value)


print(least('a', 'b'), size('ab'))
",
    ),
    // A decorator that keeps the function's name, a global bound again, and a
    // number read by its bound.
    (
        Source::Py,
        r"
from collections.abc import Callable
from functools import wraps


def loud[**P, R](f: Callable[P, R]) -> Callable[P, R]:

    @wraps(f)
    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        return f(*args, **kwargs)

    return inner


@loud
def add(a: int, b: int) -> int:
    return a + b


def half[N: float](value: N) -> float:
    return value / 2


def twice[N: float](value: N) -> float:
    return value + value


def size[N: float](value: N) -> float:
    return abs(value)


def nearest[T](items: list[T], far: Callable[[T], int]) -> T:
    return min(items, key=far)


class Stack[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> int:
        self.items.append(item)
        return len(self.items)


stack: Stack[int] = Stack()
for turn in range(2):
    print(stack.push(turn))
    stack = Stack()
print(add(1, 2), half(3), twice(2), size(-1), nearest([3, 1], lambda item: item))
",
    ),
    // A base class's constructor, and the override of a base method.
    (
        Source::Ts,
        r"
class Base<T> {
  value: T;
  constructor(value: T) { this.value = value; }
}
class Below<T> extends Base<T> {
  other: T;
  constructor(value: T, other: T) { super(value); this.other = other; }
}
console.log(new Below<string>('a', 'b').other);
",
    ),
    (
        Source::Py,
        r"
class Base[T]:
    def __init__(self, value: T) -> None:
        self.value = value

    def shown(self) -> T:
        return self.value


class Below[T](Base[T]):
    def __init__(self, value: T, other: T) -> None:
        super().__init__(value)
        self.other = other

    def shown(self) -> T:
        return self.other


def shown[T](base: Base[T]) -> T:
    return base.shown()


print(shown(Below('a', 'b')))
",
    ),
    // An item that may not be there.
    (
        Source::Ts,
        "export function f<T>(items: T[]): T | undefined { return items.length > 0 ? items[0] : undefined; }\nconsole.log(f([1]) === undefined);\n",
    ),
    // A union: made of an arm, narrowed to one, compared by the rules of its arms, and
    // compared where two arms may hold one object.
    (
        Source::Py,
        r"
class Animal:
    def __init__(self, name: str) -> None:
        self.name = name


class Dog(Animal):
    pass


class Stone:
    pass


def same(one: Animal | Dog | Stone | int, other: Animal | Dog | Stone | int) -> bool:
    return one == other


def name(held: Animal | Stone | int) -> str:
    if isinstance(held, Animal):
        return held.name
    return 'none'


dog = Dog('a')
dog.name = 'b'
print(same(dog, dog), same(dog, Stone()), same(1, dog), name(dog), name(3))
",
    ),
    // A generator, whose body raises an exception.
    (
        Source::Py,
        r"
from collections.abc import Iterator


def up_to(end: int) -> Iterator[int]:
    if end < 0:
        raise ValueError('below zero')
    for number in range(end):
        yield number


print(list(up_to(3)))
",
    ),
];

/// The operations the pass lets pass, each with the positions of the operands that
/// can hold a value of a type parameter, or one it is read from: [`TYPED`],
/// [`TYPESCRIPT`] and [`PYTHON`] have a program for every one.
const COVERED: &[(&str, &[usize])] = &[
    ("Use", &[0]),
    ("StoreBack", &[0]),
    ("FunctionNamedAs", &[0, 1]),
    ("PresentValue", &[0]),
    ("GlobalGet", &[]),
    ("GlobalSet", &[]),
    ("Closure", &[0]),
    ("List", &[0, 1]),
    ("Tuple", &[0, 1]),
    ("Struct", &[0]),
    ("Dict", &[0, 1]),
    ("ClosureCall", &[0, 1]),
    ("Len", &[0]),
    ("FunctionName", &[0]),
    ("CollectionNext", &[0]),
    ("ListPush", &[0, 1]),
    ("ListCopy", &[0]),
    ("ListConcat", &[0, 1]),
    ("PythonListRead", &[0]),
    ("PythonSliceAssign", &[0, 3]),
    ("TupleIndex", &[0]),
    ("ListCallback", &[0, 1]),
    ("DictProjection", &[0]),
    ("CollectionAt", &[0]),
    ("PythonDictRead", &[0, 1]),
    ("DictSetDefault", &[0, 1, 2]),
    ("BoundField", &[0]),
    ("BoundMethod", &[0]),
    ("BoundValue", &[0]),
    ("AccessorFunction", &[]),
    ("Binary", &[0, 1]),
    ("PyStr", &[0]),
    ("PyRepr", &[0]),
    ("PyValueInstance", &[0]),
    ("PyValueTypeName", &[0]),
    ("PyExceptionNew", &[0]),
    ("PyValueRead", &[0]),
    ("PyValueCall", &[0]),
    ("PyValueMeasured", &[0]),
    ("PySorted", &[0]),
    ("PyExtremum", &[0]),
    ("PythonListExtrema", &[0]),
    ("PyCollectionNew", &[0]),
    ("PyCollectionOp", &[0, 1]),
    ("ListContains", &[0, 1]),
    ("ListIndex", &[0, 1]),
    ("ListSlice", &[0]),
    ("ListSplice", &[0, 3]),
    ("ListUnshift", &[0, 1]),
    ("ListReverse", &[0]),
    ("ListReversed", &[0]),
    ("ListCopyWithin", &[0]),
    ("ListResize", &[0]),
    ("ListClear", &[0]),
    ("ListRepeat", &[0]),
    ("PyListDeleteAt", &[0]),
    ("PythonSliceDelete", &[0]),
    ("PythonStepSlice", &[0]),
    ("ListFromLength", &[]),
    ("ListFlat", &[0]),
    ("ListPop", &[0]),
    ("ListShift", &[0]),
    ("PyListPopAt", &[0]),
    ("ListExtend", &[0, 1]),
    ("ListInsert", &[0, 2]),
    ("ListWith", &[0, 2]),
    ("ListFill", &[0, 1]),
    ("ListRemove", &[0, 1]),
    ("ListCount", &[0, 1]),
    ("ListSort", &[0, 1]),
    ("ListSorted", &[0, 1]),
    ("ListEnumerate", &[0]),
    ("ListZip", &[0, 1]),
    ("ListReduce", &[0, 1, 2]),
    ("ListIterator", &[0]),
    ("TupleToList", &[0]),
    ("DictContainsKey", &[0, 1]),
    ("DictRemoveKey", &[0]),
    ("DictGet", &[0, 1, 2]),
    ("DictPop", &[0, 1, 2]),
    ("DictCopy", &[0]),
    ("DictClear", &[0]),
    ("DictPopItem", &[0]),
    ("DictUpdate", &[0, 1]),
    ("DictAssign", &[0, 1]),
    ("ListPairsToDict", &[0]),
    ("DictEntryPush", &[0, 1]),
    ("OptionalIndex", &[0]),
    ("OptionalField", &[0]),
    ("OptionalCoalesce", &[0, 1]),
    ("RecordSpread", &[0, 1]),
    ("IsEmpty", &[0]),
    ("Unary", &[0]),
    ("DateFromValue", &[0]),
    ("DateGetPart", &[0]),
    ("DateSetPart", &[0]),
    ("DateSetTime", &[0]),
    ("DateTimezoneOffset", &[0]),
    ("DateToIsoString", &[0]),
    ("DateToString", &[0]),
    ("DateToUtcString", &[0]),
    ("PrimitiveCast", &[0]),
];

/// Programs whose generic bodies ask an erased copy of the value.
const ERASED: &[(Source, &str)] = &[
    (
        Source::Ts,
        "export function f<T>(value: T): string { return typeof value; }\nconsole.log(f(1));\n",
    ),
    (
        Source::Ts,
        "export function f<T>(value: T): number { return value ? 1 : 2; }\nconsole.log(f(1));\n",
    ),
    (
        Source::Ts,
        "export function f<T>(value: T): void { console.log(value); }\nf(1);\n",
    ),
    (
        Source::Ts,
        "export function f<T>(value: T): string { return `${value}`; }\nconsole.log(f(1));\n",
    ),
    (
        Source::Ts,
        "export function f<T>(value: T): string { return JSON.stringify(value); }\nconsole.log(f(1));\n",
    ),
    (
        Source::Ts,
        "export function f<T>(one: T, other: T): boolean { return one === other; }\nconsole.log(f(1, 2));\n",
    ),
    (
        Source::Ts,
        "export function f<T>(items: T[], value: T): boolean { return items.includes(value); }\nconsole.log(f([1], 2));\n",
    ),
    (
        Source::Ts,
        "export function f<T>(value: T): never { throw value; }\ntry { f(1); } catch { console.log('x'); }\n",
    ),
    (
        Source::Ts,
        "class K<T extends number[]> { a: T; constructor(a: T) { this.a = a; } n(): number { const a = this.a; return a.length; } }\nconsole.log(new K([1]).n());\n",
    ),
    (
        Source::Ts,
        "class Sub { v: string = 'a'; }\nclass Box<T> { v: T; constructor(v: T) { this.v = v; } take(v: T): T { return v; } }\nclass Text extends Box<string> { take(v?: string): string { return v ?? this.v; } }\nexport function f<T>(box: Box<T>, v: T): T { return box.take(v); }\nconsole.log(f(new Text('a'), 'b'));\n",
    ),
    // Nothing prints a tuple of so many items.
    (
        Source::Py,
        r"
def show(value: tuple[int, int, int, int, int, int, int, int, int, int, int, int, int] | int) -> None:
    print(value)


show((1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13))
",
    ),
    // A generic class has no rule by which it is a key, and so has nothing that holds one.
    (
        Source::Py,
        r"
from dataclasses import dataclass


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


box = Box(1)
print(box in {box})
",
    ),
    (
        Source::Py,
        r"
from dataclasses import dataclass


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


held: dict[Box[int], int] = {Box(1): 2}
print(len(held))
",
    ),
    (
        Source::Py,
        r"
from dataclasses import dataclass


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


box = Box(1)
held: set[Box[int] | None] = {box, None}
print(None in held)
",
    ),
    (
        Source::Py,
        r"
from dataclasses import dataclass


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


box = Box(1)
print((box, 1) in {(box, 1)})
",
    ),
    (
        Source::Py,
        r"
from dataclasses import dataclass


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


row: tuple[Box[int], ...] = (Box(1), Box(2))
print(row in {row})
",
    ),
    (
        Source::Py,
        r"
from dataclasses import dataclass


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


@dataclass(frozen=True)
class Job:
    place: Box[int]


job = Job(Box(1))
print(job in {job})
",
    ),
    (
        Source::Py,
        r"
from dataclasses import dataclass


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


class Job:
    pass


@dataclass(frozen=True)
class Placed(Job):
    place: Box[int]


held: set[Job] = {Placed(Box(1)), Job()}
print(len(held))
",
    ),
];

/// The optimized MIR of `program`.
pub(super) fn lowered(language: Source, program: &str) -> Mir {
    let krate = match language {
        Source::Ts => {
            let mut ctx = HirCtx::new();
            let lowered = to_hir(program, FileId(0), &mut ctx);
            assert!(lowered.is_ok(), "{lowered:?}\n{program}");
            ctx.krate
        }
        Source::Py => {
            let mut ctx = py_frontend::HirCtx::new();
            let lowered = py_frontend::to_hir(program, FileId(0), &mut ctx);
            assert!(lowered.is_ok(), "{lowered:?}\n{program}");
            ctx.krate
        }
    };
    let Ok(mut mir) = smelt_mir::lower_hir(&krate) else {
        panic!("the program lowers:\n{program}");
    };
    smelt_mir::opt::optimize(&mut mir);
    mir
}

/// Whether `mir` is planned to carry the erased runtime.
pub(super) fn carries_the_runtime(mir: &Mir) -> bool {
    let Ok(settled) = SettledProgram::of(mir) else {
        panic!("settling failed");
    };
    let prepared = settled.prepare();
    let Ok(program) = prepared else {
        panic!("planning failed");
    };
    PlannedContext::for_reading(&program).is_ok_and(|context| context.demand().has(Need::Unknown))
}

/// The operations of `mir`, each with the positions of its operands that hold a
/// value of a type parameter.
fn operations_on_parameters(mir: &Mir, found: &mut BTreeMap<String, BTreeSet<usize>>) {
    for function in &mir.functions {
        let is_generic = |operand: &Operand| {
            let (Operand::Copy(place) | Operand::Move(place)) = operand else {
                return false;
            };
            // A part of a value counts as the value it is read from.
            let (Place::Local(local)
            | Place::Field { base: local, .. }
            | Place::Index { base: local, .. }) = place
            else {
                return false;
            };
            function.locals.get(local.index()).is_some_and(|declared| {
                generic_bindings::visit_type_params(mir, declared.ty, &mut |_| true)
            })
        };
        let mut note = |value: &Rvalue| {
            let text = format!("{value:?}");
            let name = text
                .split(|letter: char| !letter.is_alphanumeric())
                .next()
                .unwrap_or_default()
                .to_owned();
            let mut position = 0_usize;
            let entry = found.entry(name).or_default();
            value.reads(|operand| {
                if is_generic(operand) {
                    entry.insert(position);
                }
                position = position.saturating_add(1);
            });
        };
        for block in &function.blocks {
            for statement in &block.statements {
                if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                    statement
                {
                    note(value);
                }
            }
            if let Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) = &block.terminator
            {
                note(value);
            }
        }
    }
}

/// How many of the one-line programs are emitted as one: none may bring the
/// runtime in, so none may in company.
const TOGETHER: usize = 12;

/// The functions `items` as one program after `imports`, each after `opening` and
/// under a name of its own.
fn joined(imports: &str, opening: &str, items: &[&str]) -> String {
    let named = items.iter().enumerate().map(|(index, item)| {
        let own = |generics: char| (format!("f{generics}"), format!("f{index}{generics}"));
        let (typescript, python) = (own('<'), own('['));
        let numbered = if item.starts_with("f[") {
            item.replacen(&python.0, &python.1, 1)
        } else {
            item.replacen(&typescript.0, &typescript.1, 1)
        };
        format!("{opening}{numbered}\n")
    });
    std::iter::once(imports.to_owned()).chain(named).collect()
}

/// Every operation the pass lets pass is emitted without the erased runtime,
/// with a value of a type parameter at each of its operands.
#[test]
fn a_typed_use_of_a_type_parameter_needs_no_erased_runtime() {
    let mut found = BTreeMap::new();
    let mut wrong = Vec::new();
    let own = TYPED
        .iter()
        .map(|(language, program)| (*language, (*program).to_owned()));
    let typescript = TYPESCRIPT
        .chunks(TOGETHER)
        .map(|items| (Source::Ts, joined("", "\nexport ", items)));
    let python = PYTHON.chunks(TOGETHER).map(|items| {
        let imports = "from typing import Callable, Iterator\n";
        (Source::Py, joined(imports, "\n\ndef ", items))
    });
    let whole = TYPESCRIPT_PROGRAMS
        .iter()
        .map(|program| (Source::Ts, (*program).to_owned()))
        .chain(PYTHON_PROGRAMS.iter().chain(PYTHON_UNIONS).map(|program| {
            let imports = "import json\nfrom typing import Callable, Iterator\n\n\n";
            (Source::Py, format!("{imports}{program}\n"))
        }));
    for (language, program) in own.chain(typescript).chain(python).chain(whole) {
        let mir = lowered(language, &program);
        operations_on_parameters(&mir, &mut found);
        if carries_the_runtime(&mir) {
            wrong.push(format!("carries the runtime ({language:?}):{program}"));
        } else if let Err(error) = emit_source(&mir) {
            wrong.push(format!("{error} ({language:?}):{program}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let missing: Vec<_> = COVERED
        .iter()
        .filter(|(name, positions)| {
            let seen = found.get(*name);
            !positions
                .iter()
                .all(|position| seen.is_some_and(|at| at.contains(position)))
                || seen.is_none()
        })
        .collect();
    assert!(missing.is_empty(), "no program has {missing:?}: {found:?}");
}

/// A use that asks an erased copy carries the runtime, and is emitted.
#[test]
fn an_erased_use_of_a_type_parameter_needs_the_erased_runtime() {
    for (language, program) in ERASED {
        let mir = lowered(*language, program);
        assert!(carries_the_runtime(&mir), "{program}");
        let emitted = emit_source(&mir);
        assert!(emitted.is_ok(), "{emitted:?}\n{program}");
    }
}
