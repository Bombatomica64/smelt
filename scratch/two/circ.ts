class N { next: N | null = null; n = 1; }
const a = new N(); a.next = a; console.log(a);
const b = new N(), c = new N(); c.n = 2; b.next = c; c.next = b; console.log(b); console.log(c, "x", b);
console.log([b, b]); console.log({ b, k: 1 });
const list: unknown[] = [1]; list.push(list); console.log(list);
interface T { v: number; kids: T[]; up?: T }
const root: T = { v: 1, kids: [] }; root.kids.push({ v: 2, kids: [], up: root }); console.log(root); console.log(root.kids); console.log(root.kids[0]);
const map = new Map<string, unknown>(); map.set("me", map); console.log(map);
const set = new Set<unknown>(); set.add(set); set.add(1); console.log(set);
const both: any = { x: {}, y: {} }; both.x.back = both; both.y.x = both.x; both.x.self = both.x; console.log(both);
class Tree { l?: Tree; r?: Tree; p?: Tree; constructor(public k: string) {} }
const t = new Tree("t"); t.l = new Tree("l"); t.r = new Tree("r"); t.l.p = t; t.r.p = t; t.l.l = t.l; console.log(t);
console.log(`${a.n}`, a.next === a); console.error(a);
const twice = { q: 1 }; console.log([twice, twice], { a: twice, b: twice });
class E1 extends Error { self: E1 | undefined; } const e = new E1("m"); console.log(e.message);
console.log("%s", "z", a);
const m2 = new Map<N, N>([[a, a]]); console.log(m2);
