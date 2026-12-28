// A generic function held at a typed instance, then called through a function
// type that asks nothing of its arguments: every way a parameter is taken
// (owned, borrowed, a rest list, a callback), through every way the untyped
// function is held (lent to a call, or kept in a variable, a list, a record, a
// field or an answer).

const same = <T>(value: T): T => value;
function pick<T>(value: T | undefined, other: T): T {
  return value === undefined ? other : value;
}
const count = <T>(...items: T[]): number => items.length;
const after = <T>(first: T, ...items: T[]): T[] => [...items, first];
const pairs = <A, B>(a: A, b: B): [A, B] => [a, b];
const firstOf = <T>(items: T[]): T | undefined => items[0];
const held = <T>(box: { value: T }): T => box.value;
const twice = <T>(value: T, step: (value: T) => T): T => step(step(value));
const listed = <T>(value: T, times: number = 2): T[] => new Array<T>(times).fill(value);
async function load<T>(value: T): Promise<T> {
  return value;
}

const sameNumber: (value: number) => number = same;
const typed = (): void => {
  console.log(sameNumber(1));
};

type Loose = (...args: any[]) => any;

function call(fn: Loose, ...args: any[]): any {
  return fn(...args);
}
const applyOne = (fn: (value: any) => unknown, value: any): unknown => fn(value);
const applyTwo = (fn: (left: any, right: any) => unknown, left: any, right: any): unknown =>
  fn(left, right);
const keep = (fn: Loose): Loose => fn;
const keepOne = (fn: (value: any) => unknown): ((value: any) => unknown) => fn;

const orNone = (fn: Loose | null): unknown => (fn === null ? "none" : fn(undefined, "either"));
const orText = (fn: Loose | string): unknown =>
  typeof fn === "string" ? fn : fn(undefined, "armed");

class Holder {
  readonly fn: Loose;
  constructor(fn: Loose) {
    this.fn = fn;
  }
}

async function main(): Promise<void> {
  const one: (value: number) => number = same;
  const picked: (value: number | undefined, other: number) => number = pick;
  const counted: (...items: number[]) => number = count;
  const moved: (first: number, ...items: number[]) => number[] = after;
  const paired: (a: number, b: number) => [number, number] = pairs;
  const first: (items: number[]) => number | undefined = firstOf;
  const unboxed: (box: { value: number }) => number = held;
  const stepped: (value: number, step: (value: number) => number) => number = twice;
  const repeated: (value: number, times?: number) => number[] = listed;
  const loaded: (value: number) => Promise<number> = load;

  // At their own types.
  console.log(one(1), picked(undefined, 4), counted(1, 2), moved(1, 2, 3), paired(1, 2));
  console.log(first([7, 8]), unboxed({ value: 9 }), stepped(1, (value) => value * 3), repeated(5));
  console.log(await loaded(3));

  // Lent, a list of anything.
  console.log(call(one, "a"), call(picked, undefined, "b"), call(picked, { a: 1 }, 2));
  console.log(call(counted, "a", "b", "c"), call(moved, "a", "b", "c"), call(paired, "a", true));
  console.log(call(unboxed, { value: "in" }));
  console.log(call(stepped, "s", (value: any) => value + "!"), call(repeated, "r"));
  console.log(call(repeated, "r", 3), await call(loaded, "text"));

  // Lent, one and two values.
  console.log(applyOne(one, [1, 2]), applyOne(unboxed, { value: null }));
  console.log(applyTwo(picked, "p", "q"), applyTwo(paired, "l", { r: 1 }));
  console.log(await (applyOne(loaded, [1, 2]) as Promise<number[]>));

  // Kept.
  const looseOne: Loose = one;
  const loosePick: Loose = picked;
  const looseCount: Loose = counted;
  console.log(looseOne("v"), loosePick(undefined, "w"), looseCount("a", "b"));
  const table: Record<string, Loose> = { load: loaded, pick: picked, count: counted, pair: paired };
  console.log(await table["load"]!("y"), table["pick"]!(null, 1), table["count"]!("k"));
  console.log(table["pair"]!("m", "n"));
  const list: Loose[] = [one, moved, stepped];
  console.log(list[0]!("e"), list[1]!("f", "g"), list[2]!("h", (value: any) => [value]));
  console.log(new Holder(picked).fn(undefined, "field"), new Holder(counted).fn("a", "b"));
  console.log(keep(picked)(undefined, "kept"), keepOne(one)("one"), keep(counted)("a"));
  console.log(orNone(picked), orText(picked), orNone(null), orText("text"));

  // They are the functions they were.
  const anyLoad: any = loaded;
  const later = anyLoad("x");
  console.log(typeof later.then, await later);
  console.log(anyLoad === (load as any), loaded === (load as any), looseOne === (same as any));
  console.log(looseCount === (count as any), looseOne === looseCount, keep(picked) === (pick as any));
  console.log(looseOne.length, loosePick.length, looseCount.length, keep(repeated).length);
  typed();
}
main();
