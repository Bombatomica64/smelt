class Seen { items = new Set<string>(); last = ""; add(v: string): boolean { const had = this.items.has(v); this.items.add(v); this.last = v; return had; } drop(v: string): boolean { return this.items.delete(v); } again(): void { this.items.add(this.last + "!"); } wipe(): void { this.items.clear(); } }
class Pool<T> { #held = new Set<T>(); put(v: T): this { this.#held.add(v); return this; } take(v: T): boolean { return this.#held.delete(v); } get size(): number { return this.#held.size; } all(): Set<T> { return this.#held.add(this.first()); } first(): T { for (const v of this.#held) return v; throw new Error("empty"); } }
const s = new Seen(); console.log(s.add("a"), s.add("a"), s.add("b"), s.items.size, s.drop("a"), s.drop("a"), s.items.size); s.again(); console.log([...s.items].join()); s.wipe(); console.log(s.items.size);
const shared = s.items; s.add("z"); console.log(shared.size, shared === s.items);
const p = new Pool<number>().put(1).put(2).put(1); console.log(p.size, p.take(1), p.take(9), p.size, p.all().size);
interface Box { tags: Set<string>; name: string } const box: Box = { tags: new Set(["q"]), name: "n" };
box.tags.add("r"); const chained = box.tags.add("s").add("t"); console.log(box.tags.size, chained === box.tags, box.tags.delete("q"), box.tags.size);
class Graph { edges = new Map<string, Set<string>>(); link(a: string, b: string): number { if (!this.edges.has(a)) this.edges.set(a, new Set()); this.edges.get(a)!.add(b); return this.edges.get(a)!.size; } }
const g = new Graph(); console.log(g.link("a", "b"), g.link("a", "c"), g.link("a", "b"));
class Static { static all = new Set<number>(); static put(n: number): number { Static.all.add(n); return this.all.size; } } console.log(Static.put(1), Static.put(2), Static.put(1));
