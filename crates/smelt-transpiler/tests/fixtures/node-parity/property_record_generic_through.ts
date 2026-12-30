export {};
// The object behind the view is of a third, generic type.
interface Pair<A, B> { left: A; right: B; tag: string }
interface Left<T> { left: T }
interface Tagged<T> { left: T; tag: string }
interface HasLeft { one: Left<number> }
interface HasTagged { one: Tagged<number>; n: number }
const p: Pair<number, boolean> = { left: 1, right: true, tag: "p" };
const h: HasTagged = { one: { left: 0, tag: "t" }, n: 1 };
function put(to: HasLeft, l: Left<number>): void { to.one = l; l.left += 1; }
const seen: Tagged<number> = p;
put(h, seen);
console.log(h.one.left, h.one.tag, p.left);
h.one.left = 7;
console.log(p.left, p.right);
