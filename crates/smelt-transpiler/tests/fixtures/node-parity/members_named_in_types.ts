// Members named in camelCase, where a type asks for them by name.
type Money = { totalCost: number; taxRate: number; note: string };
type Cost = Pick<Money, "totalCost">; type Rest = Omit<Money, "totalCost">; type Both = Pick<Money, "totalCost" | "taxRate">;
const cost: Cost = { totalCost: 5 }; const rest: Rest = { taxRate: 1, note: "n" };
console.log(Object.keys(cost), Object.values(cost), Object.keys(rest), Object.values(rest));
function double(both: Both): number { return both.totalCost * 2 + both.taxRate; }
console.log(double({ totalCost: 2, taxRate: 1 }));
class Priced { given: Omit<Money, "note">; constructor(given: Omit<Money, "note">) { this.given = given; } sum(): number { return Object.values(this.given).reduce((a, b) => a + b, 0); } }
console.log(new Priced({ totalCost: 3, taxRate: 4 }).sum());
function read<K extends keyof Money>(m: Money, key: K): Money[K] { return m[key]; }
const first: Money["totalCost"] = read({ totalCost: 8, taxRate: 0, note: "" }, "totalCost"); console.log(first + 1);
type Parts = { [K in "totalCost" | "taxRate"]: Money[K] }; const parts: Parts = { totalCost: 1, taxRate: 2 }; console.log(parts.totalCost + parts.taxRate, Object.entries(parts));
function pick<T, K extends keyof T>(from: T, ...keys: K[]): Pick<T, K> { const out = {} as Pick<T, K>; for (const k of keys) out[k] = from[k]; return out; }
const picked = pick({ totalCost: 1, taxRate: 2, note: "x" }, "totalCost", "note"); console.log(picked, Object.keys(picked), picked.totalCost + 1);
class Limits { static maxItems = 3; static minItems = 1; } console.log(Limits.maxItems - Limits.minItems, Object.keys(Limits));
const rows = [{ totalCost: 1, taxRate: 2, note: "a" }].map(({ totalCost, ...others }) => others); console.log(rows, Object.keys(rows[0]!));
