// What writes a tuple: patterns, compound assignments, `any`, callees, loops, methods.
const p: [number, number] = [1, 2];
const q = p;
[p[0], p[1]] = [p[1], p[0]];
console.log(q[0], q[1], p === q);
const s: [string, number] = ["a", 1];
const alias = s;
s[1] = 7;
console.log(alias[1], alias);
s[1] += 3; s[1]++; s[0] += "b";
console.log(alias[0], alias[1], s === alias);
[p[0], p[1]] = [40, 50];
console.log(q);
const o: [number, number] = [0, 0];
const held = { o };
o[0] = 8; o[1] = 9;
console.log(held.o, held.o === o);
const e: [number, string] = [1, "e"];
const any: any = e;
any[0] = 70;
console.log(e[0], any === e);
function bump(t: [number, number]): [number, number] { t[0] += 100; return t; }
const back = bump(o);
console.log(o[0], back === o, back[1]);
const nested: [number, [number, number]] = [1, [2, 3]];
const inner = nested[1];
nested[1][0] = 22; inner[1] = 33;
console.log(JSON.stringify(nested), inner === nested[1]);
const rows: [string, number][] = [["x", 1], ["y", 2]];
for (const row of rows) row[1] *= 10;
console.log(rows.map(([k, v]) => k + v).join(), rows.length);
class Holder { constructor(range: [number, number]) { this.range = range; } range: [number, number]; shift(): void { this.range[0]++; this.range[1]++; } }
const range: [number, number] = [1, 2];
new Holder(range).shift();
console.log(range);
const opt: [number, string?] = [1];
const optAlias = opt;
opt[1] = "set";
console.log(optAlias[1], optAlias.length, optAlias);
