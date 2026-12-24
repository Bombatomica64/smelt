const prices: { apple: number; pear: number } = { apple: 1, pear: 2 };
for (const k in prices) console.log(k, prices[k as keyof typeof prices]);
for (const [k, v] of Object.entries(prices)) console.log(k, v);
console.log(Object.keys(prices).length, Object.values(prices).reduce((a, b) => a + b, 0), JSON.stringify(prices), prices);
const copy: Record<string, number> = { ...prices, plum: 3 };
console.log(copy);
function total(r: Record<string, number>): number { let t = 0; for (const k of Object.keys(r)) t += r[k]!; return t; }
console.log(total(prices));
const flags: { a?: boolean; b?: boolean } = {};
flags.a = true;
console.log(flags, "a" in flags, "b" in flags, Object.keys(flags));
delete flags.a;
console.log(flags, Object.keys(flags));
