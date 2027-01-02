// The keys are the names of the source, not those of the Rust fields.
type Names = { userId: number; user_id: number; "full-name": string; type: string; "2": number; Ünï: number };
const names: Names = { userId: 1, user_id: 2, "full-name": "x", type: "t", "2": 9, Ünï: 3 };
console.log(Object.keys(names), Object.values(names), Object.entries(names));
type Money = { totalCost: number; taxRate?: number; netSum: number };
const money: Money = { totalCost: 5, netSum: 4 };
console.log(Object.keys(money), Object.values(money), Object.entries(money));
const taxed: Money = { totalCost: 5, taxRate: 0.2, netSum: 4 };
console.log(Object.keys(taxed), Object.values(taxed), Object.entries(taxed));
console.log(Object.getOwnPropertyNames(taxed), Object.keys(taxed).map((key) => taxed[key as keyof Money]));
// A property that is not enumerable is not listed.
type Hidden = { totalCost: number; netSum: number };
const hid: Hidden = { totalCost: 1, netSum: 2 };
Object.defineProperty(hid, "netSum", { enumerable: false });
console.log(Object.keys(hid), Object.values(hid), Object.entries(hid), Object.getOwnPropertyNames(hid));
// The names do not call a getter, the values call it once.
type Lazy = { firstPart: number; b: number };
let calls = 0;
const lazy: Lazy = { get firstPart() { calls++; return 1; }, b: 2 };
console.log(Object.keys(lazy), calls);
console.log(Object.values(lazy), calls);
console.log(Object.entries(lazy), calls);
