// A generic function read at an instance and given to untyped code only later,
// after it has been in another typed place: a module constant, a captured
// variable, a field, an answer. It is the function it was declared as.

const same = <T>(value: T): T => value;
function pick<T>(value: T | undefined, other: T): T {
  return value === undefined ? other : value;
}
const count = <T>(...items: T[]): number => items.length;
const firstOf = <T>(items: T[]): T | undefined => items[0];

type Loose = (...args: any[]) => any;
const call = (fn: Loose, ...args: any[]): any => fn(...args);
const applyOne = (fn: (value: any) => unknown, value: any): unknown => fn(value);

// A module constant.
const one: (value: number) => number = same;
const picked: (value: number | undefined, other: number) => number = pick;
const counted: (...items: number[]) => number = count;

// A class field, and one a constructor sets.
class Holder {
  readonly step: (value: number) => number = same;
  readonly choose: (value: number | undefined, other: number) => number;
  maybe?: (value: number) => number;
  made = 0;
  constructor() {
    this.choose = pick;
  }
  get fresh(): (value: number) => number {
    this.made += 1;
    return same;
  }
}

// An answer.
let asked = 0;
function chosen(): (value: number) => number {
  asked += 1;
  return same;
}

// A binding another module, or untyped code, can write.
export let open: (value: number) => number = same;
export const reopen = (fn: (value: number) => number): void => {
  open = fn;
};

function main(): void {
  console.log(one(1), call(one, "text"), applyOne(one, [1]));
  console.log(call(picked, undefined, "other"), call(picked, { a: 1 }, 2), call(counted, "a", "b"));

  // Captured, by one closure and by one inside it.
  const local: (value: number) => number = same;
  const told = (value: any): unknown => applyOne(local, value);
  const deep = (): (() => unknown) => () => call(local, "deep");
  console.log(told("captured"), deep()());
  let after: (value: number) => number;
  const tellAfter = (): unknown => call(after, "after");
  after = same;
  console.log(tellAfter());

  // A missing element is missing.
  const first: (items: number[]) => number | undefined = firstOf;
  console.log(first([]), first([7]), call(first, []), call(first, ["x"]), applyOne(first, ["y"]));

  // Fields and answers: read or called once each.
  const holder = new Holder();
  console.log(call(holder.step, "step"), call(holder.choose, undefined, "chosen"));
  console.log(call(holder.fresh, "fresh"), holder.made, call(chosen(), "answer"), asked);

  // An absent function stays absent, a present one is the declaration.
  const orNone = (fn: Loose | undefined): unknown => (fn === undefined ? "none" : fn("there"));
  console.log(orNone(holder.maybe), typeof holder.maybe);
  holder.maybe = same;
  console.log(typeof holder.maybe, orNone(holder.maybe));
  const maybe: any = holder.maybe;
  console.log(maybe("maybe"), maybe === same);
  if (holder.maybe) console.log(call(holder.maybe, "narrowed"));
  console.log(call(holder.maybe!, "asserted"));
  const several: any[] = [holder.maybe, new Holder().maybe];
  console.log(several[0]("element"), several[1]);
  let once: ((value: number) => number) | undefined;
  const readOnce = (): unknown => orNone(once);
  const before = readOnce();
  once = same;
  console.log(before, readOnce(), call(once, "assigned"));
  let late: ((value: number) => number) | undefined;
  const readLate = (): unknown => orNone(late);
  console.log(readLate());
  late = (value) => value + 1;
  console.log(typeof late, late(1));

  // Taken away again.
  holder.maybe = undefined;
  console.log(typeof holder.maybe, orNone(holder.maybe));

  // Another function was stored since.
  reopen((value) => value * 2);
  console.log(applyOne(open, 4));

  // As a value of no type at all.
  const untyped: any = one;
  const inside: any = local;
  const field: any = holder.step;
  console.log(untyped("any"), inside("of"), field("them"));

  // One identity, and one set of properties.
  const seen = new Map<any, string>();
  seen.set(one, "module");
  seen.set(holder.step, "field");
  console.log(seen.size, seen.get(same), seen.get(local), one === (same as any), local === (one as any));
  const named: any = one;
  named.lazy = true;
  console.log((same as any).lazy, (holder.step as any).lazy, named === one);
}
main();
