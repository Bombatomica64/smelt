// A missing element of one type parameter that lands in a value of another: by a bound, through an erased place, by a call.
function pushed<T, U extends T>(items: U[], other: T): string {
  const out: T[] = [];
  out.push(items[items.length]);
  const got: T = out[0];
  return got === undefined ? "absent" : other === undefined ? "none" : "there";
}
function literal<T, U extends T>(items: U[], other: T): string {
  const item = items[items.length];
  const out: T[] = [other, item];
  const found = out.map((value) => (value === undefined ? "absent" : "there"));
  return found.join();
}
function mapped<T, U extends T>(items: U[], other: T): string {
  const item = items[items.length];
  const held = new Map<string, T>();
  held.set("a", item);
  held.set("b", other);
  const said: string[] = [];
  held.forEach((value) => said.push(value === undefined ? "absent" : "there"));
  return said.join();
}
function inRecord<T, U extends T>(items: U[], other: T): string {
  const item = items[items.length];
  const box: { value: T } = { value: other };
  box.value = item;
  const got = box.value;
  return got === undefined ? "absent" : "there";
}
function guarded<T, U extends T>(items: T[], isOne: (item: T) => item is U): string {
  const item = items[items.length];
  const list: T[] = [item];
  const kept: U[] = list.filter(isOne);
  const got: U = kept[0];
  return kept.map((value) => (value === undefined ? "absent" : "there")).join() + (got === undefined ? "!" : "?");
}
function narrowed<T, U extends T>(items: T[], isOne: (item: T) => item is U): string {
  const item = items[items.length];
  if (isOne(item)) {
    const kept: U = item;
    return kept === undefined ? "absent" : "there";
  }
  return "no";
}
function answered<T, U extends T>(items: U[], other: T, own: boolean): string {
  const pick = (): T => (own ? other : items[items.length]);
  const got = pick();
  return got === undefined ? "absent" : "there";
}
function given<T, U extends T>(items: U[], other: T): string {
  const say = (value: T): string => (value === undefined ? "absent" : "there");
  return say(items[items.length]) + say(other);
}
const anyString = (item: string): item is string => true;
const anyNumber = (item: number): item is number => true;
function hop<T, U>(items: T[], other: U): string {
  const erased: unknown = items[items.length];
  const made = erased as U;
  const all: U[] = [other, made];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
function member<T extends { a: number }, K extends keyof T>(items: T[], key: K, other: T[K]): string {
  const values: T[K][] = items.map((item) => item[key]);
  const read = values[values.length];
  const all: T[K][] = [other, read];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
function narrows<T, U extends T>(items: T[], other: U, isU: (item: T) => item is U): string {
  const item = items[items.length];
  if (!isU(item)) return "no";
  const all: U[] = [other, item];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
function two<A, B extends A, C extends B>(items: C[], other: A): string {
  const item = items[items.length];
  const all: A[] = [other, item];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
type Only<T> = T extends string ? T : T;
function chosen<T>(items: T[], other: Only<T>): string {
  const item = items[items.length] as Only<T>;
  const all: Only<T>[] = [other, item];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
function united<T, U extends T | number>(items: U[], other: T | number): string {
  const item = items[items.length];
  const all: (T | number)[] = [other, item];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
function any<T, U>(items: T[], other: U): string {
  const loose: any = items[items.length];
  const made: U = loose;
  const pair: [U, U] = [other, made];
  return pair.map((each) => (each === undefined ? "absent" : "there")).join();
}
const yes = <T, U extends T>(item: T): item is U => true;
// called with an element read in place, the same parameter
function same<T>(items: T[], other: T): string {
  const say = (value: T): string => (value === undefined ? "absent" : "there");
  return say(items[items.length]) + say(other);
}
// a container of another parameter, and one of the bound's
function inList<T, L extends T[]>(items: L, other: T): string {
  const item: T = items[items.length];
  const all: T[] = [other, item];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
// a call that turns one into another
function turned<T, U>(value: T, own: U, take: boolean): U { return take ? own : (value as unknown as U); }
function called<T, U>(items: T[], other: U): string {
  const item = items[items.length];
  const made = turned<T, U>(item, other, false);
  const all: U[] = [other, made];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
function loose<U>(value: unknown): U { return value as U; }
function loosened<T, U>(items: T[], other: U): string {
  const item = items[items.length];
  const all: U[] = [other, loose<U>(item)];
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
function moved<T, U>(from: T[], into: U[]): void { into.push(from[0]! as unknown as U); }
function moves<T, U>(items: T[], other: U): string {
  const item = items[items.length];
  const all: U[] = [other];
  const list: T[] = [item];
  moved<T, U>(list, all);
  return all.map((each) => (each === undefined ? "absent" : "there")).join();
}
// A field is of the type its record has here: `box.value` is a `T`, not a `V`.
interface Box<V> {
  value: V;
}
function crosses<A, B>(from: A, into: B[]): void {
  into.push(from as unknown as B);
}
function throughAField<T, U>(box: Box<T>, items: T[], into: U[]): string {
  box.value = items[items.length]!;
  crosses(box.value, into);
  let said = "";
  for (const item of into) said += item === undefined ? "absent " : "there ";
  return said;
}
// The type arguments grow at every call: `T`, `T[]`, `T[][]`.
function deep<T, U>(value: T, into: U[], left: number): void {
  crosses(value, into);
  if (left > 0) deep<T[], U>([value], into, left - 1);
}
function grows<T, U>(items: T[], into: U[]): string {
  deep(items[items.length] as T, into, 2);
  let said = "";
  for (const item of into) said += item === undefined ? "absent " : "there ";
  return said;
}
console.log(pushed<string, string>(["a"], "b"), pushed<number, number>([1], 2));
console.log(literal<string, string>(["a"], "b"), literal<number, number>([1], 2));
console.log(mapped<string, string>(["a"], "b"), mapped<number, number>([1], 2));
console.log(inRecord<number, number>([1], 2));
console.log(guarded<number, number>([1], anyNumber));
console.log(narrowed<string, string>(["a"], anyString), narrowed<number, number>([1], anyNumber));
console.log(answered<string, string>(["a"], "b", false), answered<number, number>([1], 2, false));
console.log(given<string, string>(["a"], "b"), given<number, number>([1], 2));
console.log(hop(["a"], "b"), hop([1], 2), member([{ a: 1 }], "a", 2));
console.log(narrows(["a"], "b", yes), narrows([1], 2, yes), two(["a"], "b"), two([1], 2));
console.log(chosen(["a"], "b"), chosen([1], 2), united<string, string>(["a"], "b"), united<string, number>([1], 2), any(["a"], "b"), any([1], 2));
console.log(same(["a"], "b"), same([1], 2), inList([1], 2));
console.log(called(["a"], "b"), called([1], 2), loosened(["a"], "b"), loosened([1], 2), moves(["a"], "b"), moves([1], 2));
console.log(throughAField({ value: "a" }, ["a"], ["b"]));
// The caller's own object is the one written.
const named: Box<string> = { value: "a" };
console.log(throughAField(named, ["a"], ["b"]), named.value === undefined);
console.log(grows(["a"], ["b"]));
