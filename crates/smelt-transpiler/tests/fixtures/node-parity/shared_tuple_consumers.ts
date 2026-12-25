// Read-only uses of tuples the program shares.
const a: [string, number] = ["a", 1];
const alias = a;
a[1] = 2;
const pairs: [string, number][] = [a, ["b", 5]];
const m = new Map(pairs);
console.log(m.get("a")! + 1, alias[1], m);
const r = Object.fromEntries(pairs);
console.log(r["b"] + 1, r);
function join(k: string, v: number): string { return k.toUpperCase() + v.toFixed(1); }
console.log(join(...a), join.apply(null, a));
const n: [number, number] = [3, 9];
const nAlias = n;
n[0] = 4;
console.log(Math.max(...n), Math.min(...nAlias, 5), new Set(n).size, [...n, ...n]);
function* gen(): Generator<[string, number]> { yield a; yield ["z", 26]; }
console.log(new Map(gen()).get("z")! + 1);
for (const [k, v = 3] of pairs) console.log(k.length + v);
pairs.forEach(([k, v], i) => console.log(k + (v + i)));
console.log(pairs.reduce((sum, [, v]) => sum + v, 0), pairs.filter((p) => p[1] > 2).length);
console.log(pairs.find(([k]) => k === "a") === a, pairs.indexOf(alias), pairs.map((p) => p[1] * 2));
function rest(...args: [string, number]): string { return args[0].toUpperCase() + (args[1] + 1); }
console.log(rest("q", 1), rest(...a));
async function main(): Promise<void> {
  const [k, v] = await Promise.all([Promise.resolve(a[0]), Promise.resolve(a[1])]);
  console.log(k.length + v);
  const got = await Promise.resolve(a);
  console.log(got === alias, got[1] + 1);
}
void main();
const sorted = pairs.slice().sort((x, y) => y[1] - x[1]);
console.log(sorted[0][0], sorted[1] === a);
const opt: [string, number?] = ["o"];
const optAlias = opt;
opt[1] = 4;
console.log(optAlias[1]);
