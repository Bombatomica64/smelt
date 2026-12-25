// A call by a built-in's name on a plain object, by the way its receiver is written.
const text = { replace(x: number): string { return "own" + x; }, size: 3 };
const nested = { inner: { replace: (x: number) => "inner" + x, split() { return ["whole"]; } }, list: [{ map: (x: number) => x * 2 }] };
function make() { return { includes(x: string) { return x + "!"; }, join: () => "joined" }; }
type Table = Record<string, (x: number) => string>;
function table(t: Table): string { return t.replace(1) + t.map(2) + t["filter"](3); }
const maybe: { [key: string]: (x: number) => string } | undefined = Object.keys(text).length ? { slice: (x) => "slice" + x } : undefined;
const calls: string[] = [];
const holder = { push(x: string) { calls.push(x); return this; }, pop() { return calls.pop(); } };
console.log(text.replace(1), text.size);
console.log(nested.inner.replace(2), nested.inner.split(), nested.list[0].map(4));
console.log(make().includes("a"), make().join());
console.log(table({ replace: (x) => "r" + x, map: (x) => "m" + x, filter: (x) => "f" + x }));
console.log(maybe?.slice(5), maybe!.slice(6));
console.log(holder.push("a").push("b").pop(), calls);
console.log((({ trim: () => "trimmed" })).trim(), { ...text }.replace(7), Object.assign({}, text).replace(8));
console.log("a-b".replace("-", "+"), [1, 2].map((x) => x + 1), "a,b".split(","), [1, 2].includes(2));
const reads = { get(key: string) { return key + "?"; }, has: (key: string) => key.length > 1, set(key: string, v: number) { return key + v; } };
console.log(reads.get("k"), reads.has("k"), reads.set("k", 1), new Map([["k", 1]]).get("k"));
