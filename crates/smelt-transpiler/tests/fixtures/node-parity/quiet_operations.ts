// Operations that run no code of the program, each on an untyped object whose every
// member changes `o`. The test `quiet_operations.rs` asks that each such operation is here.
function pair(a: unknown, b: unknown): void { console.log(a, typeof b, o.n); }
const o = { n: 1 };
const bump = <T>(answer: T): T => { o.n++; return answer; };
const u: any = {
  get length() { return bump(1); },
  get size() { return bump(1); },
  get name() { return bump("u"); },
  get value() { return bump(1); },
  get done() { return bump(true); },
  get constructor() { return bump(Object); },
  get [Symbol.toStringTag]() { return bump("U"); },
  toString() { return bump("u"); },
  valueOf() { return bump(1); },
  toJSON() { return bump("u"); },
  [Symbol.toPrimitive]() { return bump(1); },
  [Symbol.iterator]() { o.n++; return [1, 2][Symbol.iterator](); },
};
class Held { inner: any; constructor(inner: any) { this.inner = inner; } }
class Other { other = 1; }
function* steps(): Generator<any, any, any> { yield u; return u; }
function own(..._rest: any[]): any { return arguments; }
function plain(this: any, a: any): any { return a; }
const list: any[] = [u, u];
const nested: any[][] = [[u], [u]];
const set = new Set<any>([u]);
const map = new Map<any, any>([[u, u]]);
const tuple: [any, any, any] = [u, 1, u];
const arm: Held | Other | string = o.n > 0 ? new Held(u) : "text";
const maybe: any[] | undefined = o.n > 0 ? list : undefined;
const step = steps().next();
const frozen: any = { u };
pair(o.n, steps().next().done);
pair(o.n, step.done);
pair(o.n, step.value);
pair(o.n, ((): IteratorResult<any, any> => ({ value: u, done: false }))());
pair(o.n, plain.bind(u));
pair(o.n, own.name);
pair(o.n, maybe!);
pair(o.n, new Set<any>(set));
pair(o.n, [...set]);
pair(o.n, [...set.entries()]);
pair(o.n, set.values());
pair(o.n, map.entries());
pair(o.n, map.values());
pair(o.n, list.slice(0, 1));
pair(o.n, list.with(0, u));
pair(o.n, nested.flat());
pair(o.n, list.entries());
pair(o.n, [...list.entries()]);
pair(o.n, [...list.keys()]);
pair(o.n, list.toReversed());
pair(o.n, Object.isFrozen(u));
pair(o.n, Object.isSealed(frozen));
pair(o.n, new WeakSet([u]));
pair(o.n, new WeakMap([[u, u]]));
pair(o.n, own(u, u));
pair(o.n, u instanceof Map);
pair(o.n, arm instanceof Held);
pair(o.n, Array.isArray(u));
pair(o.n, typeof u);
pair(o.n, typeof arm === "string");
pair(o.n, [Object.getPrototypeOf(u)]);
pair(o.n, Object(u));
pair(o.n, Object.create(u));
pair(o.n, (([, ...rest]: [any, any, any]) => rest)(tuple));
pair(o.n, tuple[0]);
pair(o.n, maybe ?? u);
pair(o.n, (({ x = u }: { x?: any }) => x)({}));
const halves: { half: any } = { get half() { return u; } };
pair(o.n, halves);
function through(this: any, run: (a: any) => any): void { pair(o.n, run.call(this, u)); }
through.call(u, (a: any) => a);
pair(o.n, ((): IteratorResult<any, any> => ({ value: u, done: true }))());
const shelf: Record<string, any[]> = { k: list };
const shelfKey: string = o.n > 0 ? "k" : "none";
pair(o.n, shelf[shelfKey].slice(0, 1));
pair(o.n, (({ x = list }: { x?: any[] | null }) => x)({}));
pair(o.n, Array(3));
pair(o.n, Held);
let left = 2;
const walked: IterableIterator<any> = {
  next(): IteratorResult<any> { left--; return left > 0 ? { value: u, done: false } : { value: u, done: true }; },
  [Symbol.iterator](): IterableIterator<any> { return this; },
};
for (const item of walked) pair(o.n, item);
export {};
