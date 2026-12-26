// A record read at a value type that one of its entries does not have. Node gives
// the entry as it is. Here a use that needs the narrow type throws a TypeError,
// and printing, JSON, the keys and `in` answer as Node.
const own: Record<string, string> = { a: "1" };
const maybe: Record<string, string | undefined> = own;
maybe["z"] = undefined;
console.log(own["z"], own["z"] ?? "d", "z" in own, own);
console.log(JSON.stringify(own), JSON.stringify(maybe));
const counts: Record<string, number> = {};
const nulls: Record<string, number | null> = counts;
nulls["n"] = null;
console.log("n" in counts, JSON.stringify(counts), Object.keys(counts));
try { console.log(counts["n"]); } catch (error) { console.log(error instanceof TypeError); }
type Lists = Record<string, string[]>;
const mixed: Record<string, string | string[]> = { k: "v", l: ["w"] };
const lists = mixed as Lists;
console.log(Object.keys(lists), "k" in lists, lists["l"], JSON.stringify(mixed));
const t = (f: () => unknown): void => { try { console.log(f()); } catch (error) { console.log("threw", error instanceof TypeError); } };
t(() => JSON.stringify(lists));
t(() => Object.values(lists));
t(() => ({ ...lists }));
t(() => lists);
t(() => JSON.stringify(mixed));
