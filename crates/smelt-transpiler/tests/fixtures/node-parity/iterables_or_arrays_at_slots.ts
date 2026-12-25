const held: Iterable<string> | readonly string[] = "a\u{1F600}";
const set: Iterable<number> | readonly number[] = new Set([1, 2]);
console.log("bound", [...held].length, [...set].length);
function back(wide: boolean): Iterable<number> | readonly number[] { if (wide) return new Set([1, 2, 3]); return [4]; }
console.log("returned", [...back(true)].length, [...back(false)].length);
function curried(): (items: Iterable<number>) => number { return (items) => { let sum = 0; for (const item of items) sum += item; return sum; }; }
console.log("pure", curried()(new Set([1, 2])), curried()([3, 4]));
class Box { constructor(readonly items: Iterable<string> | readonly string[]) {} count(more: Iterable<string> | readonly string[]): number { return [...this.items].length + [...more].length; } }
console.log("class", new Box("abc").count(new Set(["x"])), new Box(new Map([["a", 1]]).keys()).count("yz"));
function maybe(items?: Iterable<string> | readonly string[] | null): number { return items ? [...items].length : -1; }
console.log("optional", maybe(), maybe(null), maybe("ab"), maybe(new Set(["q"])), maybe(["a", "b", "c"]));
let path: string | string[] = ["a", "b"]; if (Array.isArray(path)) { path = "joined"; } console.log("narrowed", path);
class Tally {
  static size(items: Iterable<string> | readonly string[]): number { return [...items].length; }
  sizes(first: Iterable<string> | readonly string[], ...rest: string[]): number { return [...first].length * 10 + rest.length; }
  #own(items: Iterable<string> | readonly string[]): number { return [...items].length; }
  own(): number { return this.#own(new Set(["p", "q"])); }
}
console.log("methods", Tally.size("abc"), Tally.size(new Set(["x"])), new Tally().sizes("ab", "x", "y"), new Tally().sizes(new Set(["x"])), new Tally().own());
const seen: Iterable<string> = new Set(["m", "n"]);
const untyped: any = new Set(["m", "n", "o"]);
const arrow = (items: Iterable<string> | readonly string[]) => [...items].length;
console.log("iterable", arrow(seen), arrow(untyped as Iterable<string>), Tally.size(seen), new Tally().sizes(seen, "x"), maybe(seen));
export {};
