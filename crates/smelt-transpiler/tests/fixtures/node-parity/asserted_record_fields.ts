// A generic function that stores an asserted `v!` in a record, a list or a map of
// its caller: the caller's own object is written, and what it holds keeps its type.
class Box<T> {
  value: T;
  constructor(value: T) {
    this.value = value;
  }
}
class Cell<V> {
  held: V;
  constructor(held: V) {
    this.held = held;
  }
}
interface Slot<T> {
  value: T;
  name: string;
}
function intoBox<T>(v: T | null, box: Box<T>): void {
  box.value = v!;
}
function intoCell<T>(v: T | undefined, cell: Cell<T>): void {
  cell.held = v!;
}
function intoSlot<T>(v: T | null, slot: Slot<T>): T {
  slot.value = v!;
  return slot.value;
}
function intoList<T>(v: T | undefined, list: T[]): void {
  list.push(v!);
  list[0] = v!;
}
function intoMap<T>(v: T | null, map: Map<string, T>): void {
  map.set("k", v!);
}
const count = new Box<number>(1);
intoBox(5, count);
console.log(count.value + 1);
const nullable = new Box<number | null>(1);
intoBox<number | null>(null, nullable);
console.log(nullable.value);
const text = new Cell<string>("x");
intoCell("y", text);
console.log(text.held.toUpperCase());
const maybe = new Cell<string | undefined>("x");
intoCell<string | undefined>(undefined, maybe);
console.log(maybe.held);
const boxed = new Box<string | undefined>("x");
intoBox<string | undefined>("y", boxed);
console.log(boxed.value);
const slot: Slot<number[]> = { value: [1], name: "s" };
const given = [2, 3];
console.log(intoSlot(given, slot) === given, slot.value === given, slot);
const list = [1];
intoList(4, list);
console.log(list);
const map = new Map<string, number>();
intoMap(9, map);
console.log(map.get("k"));
export {};
