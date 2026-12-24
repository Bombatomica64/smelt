interface Loop { self: Loop; n: number }
interface Named { name: string }
class Knot {
  owner?: Knot; last: Knot | null = null; both: Knot | null | undefined = null;
  constructor(public n: number) {}
  get self(): Loop { return this; }
}
const k = new Knot(7);
const o = new Knot(8);
const seen: (string | boolean)[] = [];
function all(tag: string, a: Loop, b: Loop | undefined, c: Loop | null, d: Loop | null | undefined, x: Knot): void {
  console.log(tag, a === x.owner, x.owner === a, a !== x.owner, b === x.owner, x.owner === b, b !== x.owner,
    a === x.last, x.last === a, c === x.last, x.last !== c, d === x.both, x.both === d, d !== x.both,
    b === x, x === b, c === x, d === x, a === x, x !== a);
  console.log(tag, "loose", a == x.owner, b == x.owner, b != x.owner, c == x.last, d == x.both, b == x.last, c == x.owner, d == x.owner, x.last == b, x.both != c);
  console.log(tag, "cross", d === x.owner, d === x.last, x.owner === d, x.last === d, b === x.both, c === x.both);
  console.log(tag, "views", b === d, a === b, c === d, b == c, a === d, a !== c);
  console.log(tag, "is", Object.is(a, x.owner), Object.is(x.owner, b), Object.is(c, x.last), !Object.is(d, x.both), Object.is(b, x), Object.is(d, x.owner));
}
all("none", k, undefined, null, null, k);
all("undef", k, undefined, null, undefined, k);
k.owner = k; k.last = k; k.both = k;
all("same", k, k, k, k, k);
all("other", o, o, o, o, k);
k.both = undefined;
all("mixed", k, k, null, undefined, k);

const loops: Loop[] = [o, k];
const some: (Loop | undefined)[] = [o, undefined, k];
const nulls: (Loop | null)[] = [k, null];
const knots: Knot[] = [o, k];
const gaps: (Knot | undefined)[] = [undefined, k];
function find(l: Loop, m: Loop | undefined, x: Knot): void {
  console.log(loops.includes(x), loops.indexOf(x), loops.lastIndexOf(x), some.includes(x), some.indexOf(x), nulls.includes(x), nulls.indexOf(x));
  if (x.owner) console.log(loops.includes(x.owner), loops.indexOf(x.owner));
  console.log(some.includes(x.owner), some.indexOf(x.owner), some.lastIndexOf(x.owner), nulls.includes(x.last), nulls.indexOf(x.last));
  console.log(loops.includes(l), loops.indexOf(l), some.includes(m), some.indexOf(m));
  console.log(loops.findIndex((e) => e === x.owner), some.findIndex((e) => e === x.owner), knots.findIndex((e) => e === m), gaps.findIndex((e) => e === m), gaps.some((e) => m === e));
  console.log((knots as Loop[]).includes(l), (knots as Loop[]).indexOf(l));
}
find(k, k, k);
k.owner = undefined; k.last = null;
find(o, undefined, k);

function hello(): void {}
function bye(): void {}
function fns(n: Named, f: (() => void) | undefined, g: (() => void) | null, m: Named | undefined): void {
  console.log(n === f, f === n, m === f, m !== f, m === hello, n === g, n == g, m == g, m === g, Object.is(m, f), n !== m);
  console.log([n].includes(hello), [m].includes(hello), [m, n].indexOf(f as () => void));
}
fns(hello, undefined, null, undefined);
fns(hello, hello, hello, undefined);
fns(hello, hello, hello, hello);
fns(hello, bye, bye, hello);

// Records and classes that never turn into each other compare by identity too.
interface Point { x: number }
interface Label { x: number; tag?: string }
class Dot { x = 1; next?: Dot; prev: Dot | null = null; }
const point: Point = { x: 1 };
function apart(p: Point, q: Point | undefined, r: Point | null, l: Label | undefined, d: Dot): void {
  console.log(p === d.next, d.next === p, p !== d.next, q === d.next, d.next !== q, r === d.prev, r === d.next, d.next === r, q === d.prev);
  console.log(q === l, l === q, p === l, q == d.prev, r == d.next, Object.is(q, d.next), Object.is(r, d.next), Object.is(p, l));
}
const dot = new Dot();
apart(point, undefined, null, undefined, dot);
dot.next = dot; dot.prev = dot;
apart(point, point, point, { x: 1 }, dot);

// A subclass instance, through its base and through the interface.
class Tight extends Knot { constructor() { super(3); } mark = "t"; }
const tight = new Tight();
tight.owner = tight; tight.both = tight;
function base(k: Knot, t: Tight, l: Loop | undefined): void {
  console.log(k.self === t.owner, t.self === k.owner, l === t, t.both === l, l !== k.both, k.owner === t, [l].includes(t), [t, k].indexOf(tight));
}
base(tight, tight, tight.self); base(k, tight, tight.self); base(tight, tight, undefined);

// `Object.is` tells the absences apart too, and its numbers are its own.
function same(
  n: number | null, u: number | undefined, e: number | null | undefined,
  s: string | null, t: string | undefined, p: Point | null, d: Dot | undefined, q: Point | undefined,
): void {
  console.log(Object.is(n, u), Object.is(u, n), Object.is(n, e), Object.is(e, u), Object.is(e, e), !Object.is(n, u));
  console.log(Object.is(s, t), Object.is(t, s), Object.is(p, d), Object.is(d, p), Object.is(p, q), Object.is(q, d));
}
same(null, undefined, null, null, undefined, null, undefined, undefined);
same(0, -0, 0, "a", "a", point, dot, point);
same(NaN, NaN, undefined, "a", "b", point, undefined, { x: 1 });
same(-0, 0, -0, null, "a", null, dot, point);
