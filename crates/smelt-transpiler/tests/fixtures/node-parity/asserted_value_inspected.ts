interface Opts { name: string; size: number; tags: string[] }
function keep(v: unknown): unknown { return v; }
function keys(v: object): string { return Object.keys(v).join(); }
const seen: unknown[] = [];
const raw: unknown = { name: "a", extra: 1 };
const view = raw as Opts;
console.log(keep(view) === raw, keep(raw as Opts) === raw);
seen.push(view); console.log(seen[0] === raw, seen);
console.log("extra" in view, "size" in view, Object.keys(view), Object.values(view), Object.entries(view));
console.log(JSON.stringify(view), JSON.stringify(raw as Opts), keys(view));
const u: unknown = view; console.log(u === raw, u);
const spread = { ...view }; console.log(spread.name, Object.keys(spread));
const box: { v: unknown } = { v: view }; console.log(box.v === raw);
const rec = { a: 1, b: 2 } as unknown;
console.log(Object.values(rec as { [k: string]: number }).reduce((x, y) => x + y, 0));
console.log(Object.entries(rec as { [k: string]: number }).map(([k, n]) => k + n * 2).join());
console.log(Array.isArray(view), typeof view, view ? "yes" : "no");
