// A spread beside other arguments gives a rest parameter its elements, in order.
class Tally {
  sum(...ns: number[]): number { return ns.reduce((a, b) => a + b, 0); }
  tagged(tag: string, ...ns: number[]): string { return tag + ns.join(","); }
  static many(...ns: number[]): number { return ns.length; }
  held: (...ns: number[]) => string;
  constructor(...ns: number[]) { this.held = (...more) => [...ns, ...more].join("-"); }
}
const xs = [1, 2];
const other = new Set([7, 8]);
const t = new Tally(...xs, 3);
console.log(t.sum(...xs, 4), t.sum(4, ...xs), t.sum(...xs, ...xs), t.sum(...other, 1), t.sum(...xs, ...other));
console.log(t.tagged("a", ...xs, 3), t.tagged("b", 0, ...xs), Tally.many(...xs, 9), Tally.many(9, ...xs, ...xs));
console.log(t.held(...xs, 5), t.held(5, ...xs));
const join = (...parts: string[]): string => parts.join("|");
const words = ["p", "q"];
console.log(join(...words, "r"), join("o", ...words), join(..."hi", "!"));
const all = (...items: unknown[]): number => items.length;
console.log(all(...xs, "x"), all(xs, ...xs), all([...xs, "x"]));
const table: Record<string, (...ns: number[]) => number> = { max: (...ns) => Math.max(...ns) };
console.log(table.max(...xs, 0), table["max"](...xs, 11));
const maybe: ((...ns: number[]) => number) | undefined = xs.length > 1 ? (...ns) => ns.length : undefined;
console.log(maybe?.(...xs, 3));
setTimeout((...ns: number[]) => console.log(ns.length), 0, 1, 2);
const pairs = new Map([["k", 1], ["l", 2]]);
const keys = (...entries: [string, number][]): string => entries.map(([k, n]) => k + n).join();
console.log(keys(...pairs), keys(...pairs, ["m", 3]), join(..."hi"));
function free(...parts: string[]): number { return parts.length; }
function pairsOf(...entries: [string, number][]): number { return entries.length; }
console.log(free(..."abc"), free("z", ..."abc"), pairsOf(...pairs), pairsOf(["m", 3], ...pairs));
class Joiner { static join(...parts: string[]): string { return parts.join("+"); } }
console.log(Joiner.join(..."abc"), Joiner.join(..."abc", "d"));
