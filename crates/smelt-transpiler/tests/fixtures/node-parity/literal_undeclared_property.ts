export {};
interface Sized { size: number }
interface Named extends Sized { name?: string }
let runs = 0;
const next = (): number => { runs += 1; return runs; };
const a = { size: 1, extra: next(), more: { deep: [next()] } } as Named;
console.log(JSON.stringify(a), "extra" in a, runs);
console.log(a);
a.size += 1;
a.name = "n";
console.log(JSON.stringify(a), JSON.stringify({ ...a }));
const seen = a as unknown as { extra: number };
console.log(seen.extra);
const copy = structuredClone(a);
console.log(JSON.stringify(copy));
const b = { size: 4, run: (by: number) => by * 2 } as Sized;
console.log((b as unknown as { run: (by: number) => number }).run(4), Object.keys(b).join());
const c = { size: 5, get late() { return next(); } } as Sized;
console.log(JSON.stringify(c), JSON.stringify(c));
const maybe = (flag: boolean): Sized | undefined => (flag ? ({ size: 6, extra: true } as Sized) : undefined);
console.log(JSON.stringify([maybe(true), maybe(false)]));
for (const key in maybe(true)) console.log(key);
const boxes = new Map<string, Sized>([["k", { size: 7, why: null } as Sized]]);
for (const [key, box] of boxes) console.log(key, JSON.stringify(box));
