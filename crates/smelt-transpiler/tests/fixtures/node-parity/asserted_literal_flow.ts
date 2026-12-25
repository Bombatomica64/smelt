interface Link { title: string; next: Link | null; note: string | null; tag: null }
interface Named { name: string }
interface Boxed<T> { value: T; size: number }
type Pair = { left: Named; right: Named };
class Store {
  private readonly start: Named;
  constructor(start: Named) { this.start = start; }
  size(): number { return this.start.name?.length ?? -1; }
}
function link(): Link { return { title: "c" } as Link; }
function both(): Link { return { title: "c", next: null, note: null } as Link; }
function box<T>(value: T): Boxed<T> { return { value } as Boxed<T>; }
function inline(): { a: number; b: string } { return { a: 1 } as { a: number; b: string }; }
function arrow(): Named { const make = () => ({}) as Named; return make(); }
async function later(): Promise<Named> { return {} as Named; }
function pick(flag: boolean): Pair { return (flag ? { left: { name: "l" } } : { left: {} as Named, right: { name: "r" } }) as Pair; }
function key<K extends keyof Named>(value: Named, name: K): Named[K] { return value[name]; }
function describe({ name }: Named, prefix = "p"): string { return `${prefix}:${name}`; }
function total(values: { count: number }[]): number { return values.reduce((sum, value) => sum + value.count, 0); }
console.log(link().next === undefined, link().next === null, link().next == null, typeof link().next);
console.log(both().next === undefined, both().next === null, both().next == null, typeof both().next);
console.log(link().note === undefined, `${link().note}|${both().note}`, link().tag === undefined);
console.log(JSON.stringify(link()), JSON.stringify(both()));
console.log(link().next?.title, link().note ?? "none", both().note ?? "none");
console.log(JSON.stringify(box("v")), box(1).size, box([1]).value.length);
console.log(JSON.stringify(inline()), inline().b, "x" + inline().b);
console.log(arrow().name, Object.keys(arrow()).length);
console.log(pick(true).right === undefined, pick(true).left.name, pick(false).left.name, pick(false).right.name);
console.log(key({} as Named, "name"), describe({} as Named), describe({ name: "d" }));
console.log(new Store({} as Named).size(), new Store({ name: "abc" }).size());
console.log(total([{ count: 1 }, {} as { count: number }]));
const map = new Map<string, Named>([["a", {} as Named], ["b", { name: "b" }]]);
console.log(map.get("a")?.name, map.get("b")?.name, [...map.values()].map((value) => value.name).join("-"));
const filled = { name: "f" } as Named;
const { name: other = "default" } = {} as Named;
console.log(filled.name.length, other, "name" in ({} as Named));
later().then((value) => console.log(value.name, JSON.stringify(value)));
const unnamed = {} as Named;
console.log(arrow().name === null, arrow().name == null, link().tag === null, both().tag === undefined, typeof link().tag);
console.log(unnamed.name === null, unnamed.name !== undefined, String(unnamed.name), [unnamed.name].length);
