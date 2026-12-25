// A getter in a literal whose type is a record of numbers or texts runs on each
// read of its property, and on no other use of the record.
let n = 0;
interface Bag { [key: string]: number }
const make = (): Bag => ({ get x() { n++; return n; }, y: 1 });
const sum = (record: Record<string, number>): number => Object.values(record).reduce((a, b) => a + b, 0);
const bag = make();
console.log(bag.x, bag.x, bag.y, sum(bag), n);
bag.y = 5;
bag.z = 7;
console.log(bag.y, bag.z, Object.keys(bag), "x" in bag, n);
for (const key in bag) console.log(key, bag[key]);
bag.y += 1;
delete bag.z;
console.log(bag.y, "z" in bag, Object.keys(bag).length, n);
const texts: Record<string, string> = { get a() { n++; return `t${n}`; }, b: "b" };
console.log(texts.a, texts["a"], Object.keys(texts), { ...texts }, n);
const mapped: { [K in "p" | "q"]: number } = { get p() { return ++n; }, q: 2 };
console.log(mapped.p, mapped.p, mapped.q, n);
const spread: Record<string, number> = { ...bag, get w() { return ++n; } };
console.log(spread.w, spread.w, spread.y, n);
const maybe: Record<string, number> | undefined = n > 0 ? { get x() { return ++n; } } : undefined;
console.log(maybe?.x, maybe?.x, n);
let kept = 0;
const pair: Record<string, number> = { get v() { return kept; }, set v(next: number) { kept = next * 2; } };
pair.v = 4;
console.log(pair.v, kept, JSON.stringify(pair));
const held: any = bag;
held.y = 9;
console.log(bag.y, held === bag, n);
const raw: Record<string, unknown> = { get x() { return ++n; }, y: 1 };
const read = raw as Record<string, number>;
read.y = 5;
console.log(read.x, read.x, read.y, raw.y, n);
const loose: any = { get x() { return ++n; }, y: 1 };
const typed = loose as Record<string, number>;
typed.y = 6;
console.log(typed.x, typed.x, typed.y, loose.y, n);
export {};
