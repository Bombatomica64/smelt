// `a ?? b` where `b` may be absent as well: the result is absent as `b` is, and
// `b` is evaluated only when `a` is absent.
interface Point { x: number; }
interface Dot { x: number; }
type Maybe<T> = T | null | undefined;

function chain(a?: Point, b?: Point | null): Point { return a ?? b ?? { x: 4.5 }; }
function joined(a?: Point, b?: Point | null): string {
  const r = a ?? b;
  return r === undefined ? "undefined" : r === null ? "null" : "x" + r.x;
}
function orNull(a: Maybe<Point>, b: Point | null): string {
  const r = a ?? b;
  return r === null ? "null" : "x" + r.x;
}
function orUndefined(a: Maybe<Point>, b?: Point): string {
  const r = a ?? b;
  return r === undefined ? "undefined" : "x" + r.x;
}
function dots(a?: Point, b?: Dot, c?: Dot | null): Point { return a ?? b ?? c ?? { x: 6.5 }; }
function words(a: Maybe<string>, b: Maybe<string>): string { return a ?? b ?? "none"; }
function counts(a?: number, b?: number | null): number | null | undefined { return a ?? b; }
function mixed(a: Maybe<string | number>, b: Maybe<string | number>): Maybe<string | number> { return a ?? b; }
function mixedNull(a: Maybe<string | number>, b: string | number | null): string | number | null { return a ?? b; }
function nulls(a: Point | null, b: Maybe<Point>): Maybe<Point> { return a ?? b; }
function lists(a?: number[], b?: number[] | null): number[] { return a ?? b ?? [9]; }

const p: Point = { x: 1 };
const q: Point = { x: 2 };
console.log(chain().x, chain(undefined, null).x, chain(undefined, q).x, chain(p, q).x, chain(p, null).x);
console.log(joined(), joined(undefined, null), joined(undefined, q), joined(p, null));
console.log(orNull(null, null), orNull(undefined, null), orNull(null, q), orNull(p, q));
console.log(orUndefined(null), orUndefined(undefined), orUndefined(null, q), orUndefined(p, q));
console.log(dots().x, dots(undefined, undefined, null).x, dots(undefined, q).x, dots(undefined, undefined, q).x, dots(p, q).x);
console.log(words(null, undefined), words(undefined, null), words(null, "b"), words("", "b"));
console.log(counts(), counts(undefined, null), counts(undefined, 0), counts(0, 5));
console.log(mixed(null, undefined), mixed(undefined, null), mixed(null, "b"), mixed(0, null), mixed(undefined, 7));
console.log(mixedNull(null, null), mixedNull(undefined, null), mixedNull(null, 7), mixedNull("", 7));
console.log(nulls(null, undefined), nulls(null, null), nulls(null, q)?.x, nulls(p, null)?.x, nulls(p, undefined)?.x);
console.log(lists().length, lists(undefined, null)[0], lists(undefined, [])!.length, lists([1, 2], null).length);

// The object is the same one, on either side.
const seen = chain(undefined, q);
seen.x = 7;
chain(p, q).x = 8;
console.log(p.x, q.x);

// The fallback runs only when it is needed.
let calls = 0;
function late(found: Maybe<Point>): Maybe<Point> { calls += 1; return found; }
function lateNull(found: Point | null): Point | null { calls += 1; return found; }
function lateUndefined(found?: Point): Point | undefined { calls += 1; return found; }
function lazily(a: Maybe<Point>, b?: Point): string {
  const first = a ?? late(null);
  const second = b ?? late(undefined);
  const third = a ?? lateNull(null);
  const fourth = b ?? lateNull(null);
  const fifth = a ?? lateUndefined();
  return [first?.x, second?.x, third?.x, fourth?.x, fifth?.x].join() + " " + calls;
}
console.log(lazily(p, q));
console.log(lazily(null, q));
console.log(lazily(undefined));
console.log(lazily(p));
