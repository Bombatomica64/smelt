interface Ring { next: Ring; n: number }
class Link { constructor(public n: number) {} get next(): Ring { return this; } }
const l = new Link(3), k = new Link(3);
console.log(l.next === l, l.next !== l, l.next === k, l.next.next === l, l === l.next, l.next === l.next, l.next.next === k.next);
interface P { n: number; up?: P }
class L { constructor(public n: number) {} get up(): P { return this; } }
const p = new L(1); console.log(p.up === p, p.up!.up === p, p.up === new L(1));
interface Plain { n: number }
class M { constructor(public n: number) {} get me(): Plain { return this; } self(): Plain { return this; } }
const m = new M(1); console.log(m.me === m, m.self() === m, m.me === m.self());
const r: Ring = l; console.log(r === l, r === k, l === r, r.next === r, r == l);
function same(a: Ring, b: Link): boolean { return a === b; } console.log(same(l, l), same(k, l), same(l.next, l));
const found = [l.next, k.next]; console.log(found[0] === l, found.indexOf(r), found.includes(k));
const o: Ring | undefined = l.next; console.log(o === l, o !== undefined && o === k);
l.n = 9; console.log(r.n, l.next.n, (l.next === l) === true);
