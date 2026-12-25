// Loops over entries in a program that also writes one pair.
const w: [string, number] = ["w", 0];
const wAlias = w;
w[1] = 1;
const o: Record<string, number> = {};
for (let i = 0; i < 1000; i++) o["k" + i] = i;
let total = wAlias[1];
for (let r = 0; r < 5; r++) for (const [k, v] of Object.entries(o)) total += k.length + v;
console.log(total);
console.log(Object.entries(o).map(([k, v]) => k.length + v).reduce((a, b) => a + b, 0));
