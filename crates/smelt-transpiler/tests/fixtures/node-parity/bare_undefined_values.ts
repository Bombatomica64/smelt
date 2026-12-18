// A value typed exactly `undefined` (or `void`) prints, stringifies,
// compares and erases as `undefined`; one typed exactly `null` as `null`.
// Both carry no data, so the static type is the only witness: a generic
// body instantiated at either one must still tell them apart.

function wrap<T>(x: T): T[] { const out = [x]; console.log(out); return out; }
wrap(null);
wrap(undefined);

function id<T>(x: T): T { return x; }
function isUndef<T>(x: T): boolean { return x === undefined; }
function isNull<T>(x: T): boolean { return x === null; }
function pair<T>(a: T, b: T): T[] { return [a, b]; }
function constant<const T>(value: T): () => T { return () => value; }

const u: undefined = undefined;
const n: null = null;
console.log(u, n, [u, u], [n], { k: u });
console.log(JSON.stringify({ k: u, n: null }), JSON.stringify([u]));
console.log(id(undefined), id(null));

const gu = id(undefined);
const gn = id(null);
console.log(isUndef(gu), isNull(gu), isUndef(gn), isNull(gn));
console.log(gu === undefined, gn === null, gu == null, gn == undefined);
console.log(typeof gu, typeof gn, typeof u);
console.log(String(u), `${u}`, String(undefined) + "|" + String(null) + "|" + `${undefined}-${null}`);

const answersUndefined = (): undefined => undefined;
console.log(answersUndefined());

const cu = constant(undefined);
const cn = constant(null);
console.log(cu(), cn(), { a: cu(), b: cn() });

const mixed = [1, null, undefined];
console.log(mixed, mixed.length, mixed[1] === null, mixed[2] === undefined);
const nullish = [null, undefined, null];
console.log(nullish, JSON.stringify(nullish));

const pick = (c: boolean) => (c ? null : undefined);
console.log(pick(true), pick(false), pick(true) === null, pick(false) === undefined);

function nothing(): number | null | undefined { if (Math.random() > 2) return 1; return; }
console.log(nothing(), nothing() === undefined);
function answersNull() { return null; }
console.log(answersNull(), [answersNull()]);

console.log(pair(undefined, undefined), pair(null, null));
console.log(JSON.stringify({ a: undefined, b: null, c: [undefined, null] }));

const missing = new Map<string, number>();
console.log(missing.get("x"));
const optional: { x?: number; y: number | null } = { y: null };
console.log(optional, optional.x, optional.y);

console.log([undefined, undefined].map(() => undefined));
let later: undefined;
console.log(later);
const voidCall = (() => {})();
console.log(voidCall);

// A union with an erased arm holds `null` and `undefined` in the erased value.
function erasedNull(value?: object | string | null): string {
  return value === null ? "null" : value === undefined ? "undefined" : typeof value;
}
console.log(erasedNull(null), erasedNull(), erasedNull("a"), erasedNull({}));

// A record of `undefined` keeps its type, and its entries stay `undefined`.
const holder = { a: undefined };
const erasedHolder: unknown = holder;
console.log(holder, JSON.stringify(holder), typeof (erasedHolder as Record<string, unknown>).a);

// A record whose one member is `null` holds `null`, and one whose member is
// `null | undefined` holds whichever was written (remeda's `mergeDeep` test).
const nullHolder = { foo: null };
const eitherHolder: { foo: null | undefined } = { foo: null };
const erasedNullHolder: unknown = nullHolder;
console.log(nullHolder, JSON.stringify(nullHolder), eitherHolder, eitherHolder.foo === null);
console.log((erasedNullHolder as Record<string, unknown>).foo === null);

// A union whose absent arms are bare narrows by the test written: a loose
// `== null` rules out both, a strict one only the value it names.
type Criterion = ((x: number) => unknown) | string | string[] | null | undefined;
function describeCriterion(c: Criterion | { key: string }): string {
  if (c !== null && typeof c === "object") {
    return Array.isArray(c) ? "list" : "key " + c.key;
  }
  if (c == null) return "nullish " + String(c);
  return typeof c;
}
function strictAbsent(c: Criterion): string {
  if (c !== null) return c === undefined ? "undefined" : typeof c;
  return "null " + String(c);
}
console.log(describeCriterion(null), describeCriterion(undefined), describeCriterion(["a"]), describeCriterion({ key: "k" }), describeCriterion("s"));
console.log(strictAbsent(null), strictAbsent(undefined), strictAbsent("s"));
// A function that can throw, returns `unknown` and falls off its end answers
// `undefined`, which `!== undefined` tests apart from `null`.
function pickNumber(value: unknown): unknown {
  if (value === "boom") throw new Error("boom");
  if (typeof value === "number") return value;
}
const picked = pickNumber("s");
console.log(picked, picked !== undefined, picked === null, pickNumber(2));
