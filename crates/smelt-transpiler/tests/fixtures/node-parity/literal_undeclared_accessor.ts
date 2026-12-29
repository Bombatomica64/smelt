export {};
interface Sized { size: number }
let runs = 0;
const c = { size: 5, get late() { runs += 1; return this.size + runs; } } as Sized;
console.log(JSON.stringify(c), JSON.stringify(c));
console.log(c, Object.keys(c).join());
const seen: any = c;
c.size = 10;
console.log(seen.late, runs);
let held = 0;
const d = { size: 1, get both() { return held; }, set both(to: number) { held = to; } } as Sized;
(d as unknown as { both: number }).both = 4;
console.log(held, JSON.stringify(d));
