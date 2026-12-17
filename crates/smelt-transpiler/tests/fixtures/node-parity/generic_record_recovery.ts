// Values that cross a generic's erased seam keep everything they hold.
class Inner { constructor(public n: number) {} bump(): void { this.n += 1; } }
class Box {
  label = "box";
  constructor(
    public fn: () => number,
    public err: Error,
    public when: Date,
    public re: RegExp,
    public inner: Inner,
    public maybe: Inner | undefined,
    public list: Inner[],
    public seen: Map<string, Inner>,
  ) {}
  bump(): void { this.inner.bump(); }
}
interface Plain { fn: () => number; err: Error; when: Date; re: RegExp; inner: Inner; opt?: Date }

function shallow(value: any): any {
  const out: any = {};
  for (const key of Object.keys(value)) { out[key] = value[key]; }
  return out;
}
function copyOf<T>(value: T): T { return shallow(value); }
function forward<T>(value: T): T { return copyOf(value); }

const b = new Box(() => 7, new Error("boom"), new Date(5), /a+/g, new Inner(1), new Inner(2), [new Inner(3)], new Map([["k", new Inner(4)]]));
const c = forward(b);
console.log(c === b, c.label, c.fn(), c.fn === b.fn, c.err.message, c.when.getTime(), c.re.source, c.re.flags);
console.log(c.inner.n, c.inner === b.inner, c.maybe?.n, c.list.length, c.list[0]?.n, c.seen.get("k")?.n);
c.inner.bump();
console.log(b.inner.n);

const p: Plain = { fn: () => 8, err: new Error("bang"), when: new Date(6), re: /b/, inner: new Inner(9), opt: new Date(1) };
const q = forward(p);
console.log(q.fn(), q.err.message, q.when.getTime(), q.re.source, q.inner.n, q.inner === p.inner, q.opt?.getTime());

class Opt { constructor(public cb?: (n: number) => number, public big: bigint = 3n, public key: symbol = Symbol.for("k")) {} }
interface OptPlain { cb?: (n: number) => number; sub: { when: Date } }
const o = forward(new Opt((n) => n + 1));
console.log(o.cb?.(1), o.big === 3n, o.key === Symbol.for("k"), forward(new Opt()).cb === undefined);
const op: OptPlain = { cb: (n) => n * 2, sub: { when: new Date(77) } };
const oq = forward(op);
console.log(oq.cb?.(4), oq.cb === op.cb, oq.sub.when.getTime());

// A generic body that takes its `T` apart as a function: `T` must not lift.
function detach<T>(value: T): T {
  if (typeof value === "function") return value.bind({});
  const out: any = {};
  for (const key of Object.keys(value as any)) { out[key] = (value as any)[key]; }
  return out;
}
function detachAll<T>(value: T): T { return detach(value); }
const inc = (n: number): number => n + 1;
console.log(typeof detachAll(inc), detachAll({ a: 1 }).a);

// An inner `any`-returning function behind a generic rest signature.
function wrapWith<T, U, V>(value: T, wrapper: (value: T, ...args: U[]) => V): (...args: U[]) => V {
  return function (...args: any[]): any { return (wrapper as any)(value, ...args); };
}
const joined = wrapWith("x", (head: string, ...rest: number[]) => head + rest.join("-"));
console.log(joined(1, 2, 3), joined());
function wrapTwice<T>(value: T): string { return wrapWith(value, (head: T, ...rest: number[]) => `${String(head)}:${rest.length}`)(1, 2); }
console.log(wrapTwice("y"));

// A union arm lowered against another arm's `T` slot.
interface Hit<T> { matched: true; value: T }
interface Miss { matched: false; value: string[] }
function outcome<T>(input: T, hit: boolean): Hit<T> | Miss {
  return hit ? { matched: true, value: input } : { matched: false, value: ["none"] };
}
function valueOf<T>(input: T, hit: boolean): unknown { return outcome(input, hit).value; }
console.log(valueOf(7, true), valueOf("s", true), valueOf(7, false));
function same<T>(value: T): T { return value; }
function outer<T>(value: T): T { return same(value); }
console.log(outer(inc)(2), outer(inc) === inc, outer(5));

// Operations on a bare `T` narrowed at run time.
function nameOf<T>(value: T): string { return typeof value === "function" ? value.name : "none"; }
function callIt<T>(value: T): T { if (typeof value === "function") { value(); } return value; }
function applyIt<T>(value: T): T { if (typeof value === "function") { value.apply(undefined, [4]); value.call(undefined, 5); } return value; }
function mapIt<T>(value: T): T { if (Array.isArray(value)) { value.forEach((x) => console.log("item", x)); } return value; }
console.log(nameOf(3), nameOf("a"), callIt(3), applyIt("x"), mapIt([7]), mapIt("q"));
function tryIt<T>(value: T): T {
  try { if (typeof value === "function") { value(); } } catch { console.log("threw"); }
  return value;
}
console.log(tryIt(3), tryIt("t"));
