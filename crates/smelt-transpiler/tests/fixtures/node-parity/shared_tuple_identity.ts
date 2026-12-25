const a: [number, string] = [1, "a"];
const b: [number, string] = [1, "a"];
const c = a;
function same<T>(x: T, y: T): boolean { return x === y; }
console.log(a === b, a === c, same(a, b), same(a, c));
const u: unknown = a;
console.log(u === a, u === b);
const weak = new WeakMap<[number, string], number>();
weak.set(a, 1);
console.log(weak.get(c), weak.get(b), weak.has(a));
const ws = new WeakSet<[number, string]>([a]);
console.log(ws.has(c), ws.has(b));
const map = new Map<[number, string], string>([[a, "first"], [b, "second"]]);
console.log(map.size, map.get(c), map.get([1, "a"]));
const set = new Set([a, b, c]);
console.log(set.size, set.has(c), set.has([1, "a"]));
switch (c) { case b: console.log("b"); break; case a: console.log("a"); break; default: console.log("none"); }
const list: [number, string][] = [b, a];
console.log(list.indexOf(c), list.includes(c), list.includes([1, "a"]), list.findIndex((x) => x === a));
console.log(Object.is(a, c), Object.is(a, b));
const pair: [number, number] = [1, 2];
const xs = pair as number[];
console.log(xs === pair);
