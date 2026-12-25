interface A { child: A | null; x: number }
interface B { child: B | null; y: number }
interface AB extends A, B { child: AB | null }
const ab: AB = { child: { child: null, x: 3, y: 4 }, x: 1, y: 2 };
const b: B = ab;
b.y = 40;
console.log(ab.y);
if (b.child) b.child.y = 50;
console.log(ab.child?.y, ab.child === b.child);
const other: B = { child: null, y: 60 };
b.child = other;
console.log(b.child === other, b.child?.y, JSON.stringify(ab), JSON.stringify(b), Object.keys(ab).join());
b.child = null;
console.log(ab.child, b.child, JSON.stringify(ab));

interface P { inner: { a: number }; n: number }
interface Q { inner: { a: number; b: number }; n: number }
const q: Q = { inner: { a: 1, b: 2 }, n: 1 };
const p: P = q;
p.n = 9;
p.inner.a = 7;
console.log(q.n, q.inner.a, JSON.stringify(p));
p.inner = { a: 5 };
console.log(p.inner.a, JSON.stringify(q));

interface XY { child: XY | null; x: number; y: number }
interface YX { child: YX | null; y: number; x: number }
const xy: XY = { child: { child: null, x: 3, y: 4 }, x: 1, y: 2 };
const yx: YX = xy;
yx.y = 41;
if (yx.child) yx.child.x = 31;
console.log(xy.y, xy.child?.x, JSON.stringify(yx));
const back: XY = yx;
console.log(back === xy, back.child === xy.child);
export {};
