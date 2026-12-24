function attempt(name: string, run: () => string): void {
  let text = "";
  try { text = run(); } catch (error) { text = "throws " + (error instanceof Error ? error.name : "?"); }
  console.log(name + " -> " + text);
}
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
attempt(`chain().x`, () => String(chain().x));
attempt(`chain(undefined, null).x`, () => String(chain(undefined, null).x));
attempt(`chain(undefined, q).x`, () => String(chain(undefined, q).x));
attempt(`chain(p, q).x`, () => String(chain(p, q).x));
attempt(`chain(p, null).x`, () => String(chain(p, null).x));
attempt(`joined()`, () => String(joined()));
attempt(`joined(undefined, null)`, () => String(joined(undefined, null)));
attempt(`joined(undefined, q)`, () => String(joined(undefined, q)));
attempt(`joined(p, null)`, () => String(joined(p, null)));
attempt(`orNull(null, null)`, () => String(orNull(null, null)));
attempt(`orNull(undefined, null)`, () => String(orNull(undefined, null)));
attempt(`orNull(null, q)`, () => String(orNull(null, q)));
attempt(`orNull(p, q)`, () => String(orNull(p, q)));
attempt(`orUndefined(null)`, () => String(orUndefined(null)));
attempt(`orUndefined(undefined)`, () => String(orUndefined(undefined)));
attempt(`orUndefined(null, q)`, () => String(orUndefined(null, q)));
attempt(`orUndefined(p, q)`, () => String(orUndefined(p, q)));
attempt(`dots().x`, () => String(dots().x));
attempt(`dots(undefined, undefined, null).x`, () => String(dots(undefined, undefined, null).x));
attempt(`dots(undefined, q).x`, () => String(dots(undefined, q).x));
attempt(`dots(undefined, undefined, q).x`, () => String(dots(undefined, undefined, q).x));
attempt(`dots(p, q).x`, () => String(dots(p, q).x));
attempt(`words(null, undefined)`, () => String(words(null, undefined)));
attempt(`words(undefined, null)`, () => String(words(undefined, null)));
attempt(`words(null, "b")`, () => String(words(null, "b")));
attempt(`words("", "b")`, () => String(words("", "b")));
attempt(`counts()`, () => String(counts()));
attempt(`counts(undefined, null)`, () => String(counts(undefined, null)));
attempt(`counts(undefined, 0)`, () => String(counts(undefined, 0)));
attempt(`counts(0, 5)`, () => String(counts(0, 5)));
attempt(`mixed(null, undefined)`, () => String(mixed(null, undefined)));
attempt(`mixed(undefined, null)`, () => String(mixed(undefined, null)));
attempt(`mixed(null, "b")`, () => String(mixed(null, "b")));
attempt(`mixed(0, null)`, () => String(mixed(0, null)));
attempt(`mixed(undefined, 7)`, () => String(mixed(undefined, 7)));
attempt(`mixedNull(null, null)`, () => String(mixedNull(null, null)));
attempt(`mixedNull(undefined, null)`, () => String(mixedNull(undefined, null)));
attempt(`mixedNull(null, 7)`, () => String(mixedNull(null, 7)));
attempt(`mixedNull("", 7)`, () => String(mixedNull("", 7)));
attempt(`nulls(null, undefined)`, () => String(nulls(null, undefined)));
attempt(`nulls(null, null)`, () => String(nulls(null, null)));
attempt(`nulls(null, q)?.x`, () => String(nulls(null, q)?.x));
attempt(`nulls(p, null)?.x`, () => String(nulls(p, null)?.x));
attempt(`nulls(p, undefined)?.x`, () => String(nulls(p, undefined)?.x));
attempt(`lists().length`, () => String(lists().length));
attempt(`lists(undefined, null)[0]`, () => String(lists(undefined, null)[0]));
attempt(`lists(undefined, [])!.length`, () => String(lists(undefined, [])!.length));
attempt(`lists([1, 2], null).length`, () => String(lists([1, 2], null).length));

// The object is the same one, on either side.
const seen = chain(undefined, q);
seen.x = 7;
chain(p, q).x = 8;
attempt(`p.x`, () => String(p.x));
attempt(`q.x`, () => String(q.x));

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
attempt(`lazily(p, q)`, () => String(lazily(p, q)));
attempt(`lazily(null, q)`, () => String(lazily(null, q)));
attempt(`lazily(undefined)`, () => String(lazily(undefined)));
attempt(`lazily(p)`, () => String(lazily(p)));
