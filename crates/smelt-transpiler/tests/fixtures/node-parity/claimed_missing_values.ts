export {};
// `T[K]` promises a value; the key may not be there.
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
interface Sizes { small: number; name: string }
const partial = { small: 1 } as Sizes;
const other = { name: "n" } as Sizes;
console.log(get(partial, "name") ?? "none", get(other, "small") ?? 7);
if (get(partial, "name")) console.log("has"); else console.log("has not");
if (!get(other, "small")) console.log("no size");
const x: number | undefined = get(other, "small");
console.log(x, typeof get(other, "small"), get(other, "small") === undefined);
console.log(get(other, "small") == null, get(partial, "small") !== undefined);
console.log(`${get(other, "small")}`, String(get(partial, "name")), JSON.stringify(get(other, "name")));
console.log(get(partial, "name")?.length, get(partial, "small") + 1);
const held = get(other, "small");
console.log(held, held ?? 3, held === undefined ? "gone" : "there");
if (held) console.log("bad"); else console.log("empty");
const list: unknown[] = [get(other, "small"), get(other, "name")];
console.log(list);
function pass(o: Sizes): number { return get(o, "small"); }
console.log(pass(partial));
const pick = held || 9;
console.log(pick + 1, get(other, "small") || 4);
try { console.log(get(partial, "name").length); } catch (error) { console.log(error instanceof TypeError); }
