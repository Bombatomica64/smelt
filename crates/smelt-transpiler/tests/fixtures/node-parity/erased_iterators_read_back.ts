function* nat(): Generator<number, void, undefined> { let n = 0; try { while (true) { if (n > 3) return; yield n++; } } finally { console.log("closed"); } }
const store: Record<string, unknown> = { it: nat(), m: new Map([["a", 1]]).entries() };
const it = store.it as Iterator<number>; console.log(it.next().value, it.next().value);
const g = store.it as Generator<number, void, undefined>; for (const x of g) { console.log("x", x); break; }
console.log(g.next());
const es = store.m as IterableIterator<[string, number]>; for (const [k, v] of es) console.log(k, v + 1);
let n = 0; const own: unknown = { next() { return n < 2 ? { value: n++, done: false } : { value: undefined, done: true }; }, [Symbol.iterator]() { return this; } };
for (const x of own as IterableIterator<number>) console.log(x * 2);
async function* slow(): AsyncGenerator<string, void, undefined> { yield "p"; yield "q"; }
const held: unknown = slow();
async function main() { for await (const s of held as AsyncGenerator<string, void, undefined>) console.log(s.toUpperCase()); }
main();
