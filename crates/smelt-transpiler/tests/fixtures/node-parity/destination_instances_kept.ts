// Calls whose destination asks for a wider instance, and which keep their own.
// Only reported: Node accepts them, and Rust has no conversion between the two.
class Box<T> {
  value: T;
  constructor(value: T) { this.value = value; }
}
type Wide = number | string;
function boxed<T>(value: T): Box<T> { return new Box(value); }
function first<T>(values: T[]): Box<T> { return new Box(values[0]!); }
function made<T>(make: () => T): Box<T> { return new Box(make()); }
function again<T>(box: Box<T>): Box<T> { return new Box(box.value); }
function many<T>(...values: T[]): Box<T> { return new Box(values[0]!); }
function doubled<T extends number>(value: T): Box<T> { return new Box((value.toFixed(1), value)); }
function seen<T>(value: T, note: (value: T) => void): Box<T> { note(value); return new Box(value); }
export function object(xs: number[]): Box<number[] | string> { return boxed(xs); }
export function list(xs: number[]): Box<Wide> { return first(xs); }
export function callback(): Box<Wide> { return made(() => 3); }
export function instance(box: Box<number>): Box<Wide> { return again(box); }
export function rest(): Box<Wide> { return many(1, 2); }
export function bound(): Box<Wide> { return doubled(3); }
export function consumer(note: (value: number) => void): Box<Wide> { return seen(3, note as (value: Wide) => void); }
export function maybeNull(value: number | null): Box<number | string | null> { return boxed(value); }
export function erased(): Box<unknown> { return boxed(3); }
export function same(): Box<number> { return boxed(3); }
export function read(): number { const box = boxed(3); return box.value; }
export function twice(): Box<number> { const box = boxed(3); const wide: Box<Wide> = box; wide.value = 4; return box; }
function limited<T extends number | string>(value: T): Box<T> { return new Box(value); }
function flagged<T extends boolean>(value: T): Box<T> { return new Box(value); }
function sized<T extends { length: number }>(value: T): Box<T> { return new Box((value.length, value)); }
export function boundUnion(): Box<number | string | boolean> { return limited(3); }
export function boundFlag(): Box<boolean | string> { return flagged(true); }
export function boundSized(): Box<string | number> { return sized("abc"); }
export function boundSizedOk(): Box<string | undefined> { return sized("abc"); }
export function asserted(value: unknown): Box<number> { return boxed(value) as Box<number>; }
