const h = new Headers([["b", "1"], ["a", "2"]]);
const p = new URLSearchParams("q=1&z=2&q=3");
const f = new FormData(); f.append("n", "v"); f.append("m", "w");
console.log(Array.from(h), [...h], Array.from(h, ([k, v]) => k + v));
console.log(Array.from(p), [...p], Array.from(p, ([k, v]) => k + v));
console.log(Array.from(f), [...f], [...f].length);
for (const [k, v] of h) console.log(k, v);
for (const [k, v] of p) console.log(k, v);
for (const [k, v] of f) console.log(k, v);
console.log(new Map(h), new Map(p), Object.fromEntries(h), Object.fromEntries(p), Object.fromEntries(f));
const [[first]] = p; const [one] = h; console.log(first, one);
console.log([["x", "y"], ...h, ...p].length, [0, ...h].length);
const keys: string[] = []; keys.push(...[...h].map(([k]) => k)); console.log(keys);
function pairs(entries: Iterable<[string, string]>): string { let out = ""; for (const [k, v] of entries) out += k + v; return out; }
console.log(pairs(h), pairs(p));
console.log(new URLSearchParams(p).toString(), new Headers(h).get("a"), new URLSearchParams([...p]).toString());
console.log(new Set(p).size, Math.max(...Array.from(p, ([, v]) => Number(v))));
p.forEach((v, k) => console.log(k, v)); h.forEach((v, k) => console.log(k, v)); f.forEach((v, k) => console.log(k, v));
function tell(...rows: unknown[]): number { return rows.length; }
console.log(tell(...h), tell(...p), tell(...f));
function report(value: unknown, key: string, whole: object): void { console.log(key, value, whole === h || whole === p || whole === f); }
h.forEach(report); p.forEach(report); f.forEach(report);
h.forEach((v, k, all) => console.log(k, v, all.get(k))); p.forEach((v) => console.log(v)); f.forEach((v) => console.log(v));
const seen: string[] = []; const nothing = p.forEach((v) => seen.push(v)); console.log(seen, nothing);
