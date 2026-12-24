// A bound function (`f.bind(self, ..)`) called with rest, optional and defaulted parameters.
function rest(a: number, ...more: number[]): string { return a + ":" + more.join(","); }
const r1 = rest.bind(null);
console.log(r1(1, 2, 3), r1.length);
const r2 = rest.bind(null, 1);
console.log(r2(2, 3), r2.length);
const r3 = rest.bind(null, 1, 2);
console.log(r3(3), r3.length);
function opt(a: number, b?: number): string { return a + "/" + String(b); }
const o1 = opt.bind(null, 1);
console.log(o1(), o1(2), o1.length);
const o2 = opt.bind(null);
console.log(o2(1), o2.length);
function def(a: number, b = 5): number { return a + b; }
const d1 = def.bind(null);
console.log(d1(1), d1(1, 1), d1.length);
const chain = def.bind(null).bind(null, 1);
console.log(chain(), chain.length, chain.name);
const all = def.bind(null, 1, 2);
console.log(all(), all.length);
