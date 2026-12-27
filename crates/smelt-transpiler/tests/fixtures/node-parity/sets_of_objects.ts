// An object joins the sets it holds itself, and a set stays a set in the
// erased view of the object that holds it.
class Peer {
  links = new Set<Peer>();
  ranks = new Map<Peer, number>();
  words = new Set<string>(["w"]);
  name: string;
  constructor(name: string) { this.name = name; }
  join(other: Peer): void { this.links.add(this); this.links.add(other); this.ranks.set(this, this.links.size); }
}
const a = new Peer("a");
const b = new Peer("b");
a.join(b); a.join(a);
console.log(a.links.size, a.links.has(a), a.links.has(b), b.links.has(b), a.ranks.get(a), a.links.delete(a), a.links.size);
const seen: unknown = b;
console.log(seen, (seen as { words: unknown }).words instanceof Set, (seen as { links: unknown }).links === b.links);

// A class extending a container, held by itself.
class Graph extends Map<string, Graph> { label = "g"; }
const g = new Graph(); g.set("self", g); g.set("other", new Graph()); console.log(g);
class Bag extends Set<Bag> {}
const bag = new Bag(); bag.add(bag); bag.add(new Bag()); console.log(bag, bag.has(bag), bag.size);
class Links extends Set<Peer> { note = "l"; }
const erased: unknown = new Links([b]); console.log(erased, String(erased));

// A tag whose getter states no type.
class Tagged extends Map<string, number> { get [Symbol.toStringTag]() { return "T"; } }
const t = new Tagged([["a", 1]]); console.log(t, `${t}`, String(t as unknown));
for (const [k, v] of t) { if (v < 3) t.set(k + k, v + 1); console.log(k, v); }
const it = t.entries(); t.delete("a"); console.log(it.next().value, [...t.keys()]);
