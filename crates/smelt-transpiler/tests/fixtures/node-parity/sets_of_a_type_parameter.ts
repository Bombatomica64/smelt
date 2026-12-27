function addTo<T>(s: Set<T>, x: T): Set<T> { s.add(x); return s; }
class Box<T> {
  items = new Set<T>();
  put(x: T): void { this.items.add(x); }
  all(): Set<T> { return this.items; }
}
const names = new Set<string>(["a"]);
const back = addTo(names, "b");
console.log(names.size, back === names, [...back].join());
const box = new Box<string>();
box.put("p");
box.items.add("q");
const seen: Set<string> = box.items;
seen.add("r");
const all = box.all();
all.add("s");
console.log(box.items.size, all === box.items, [...seen].join());
box.items = names;
box.put("z");
console.log(names.has("z"), names.size);
class Kept<T> {
  items = new Set<T>();
  put(x: T): void { this.items.add(x); }
}
class Names extends Kept<string> {
  shout(): string { return [...this.items].join("!"); }
  mine(): Set<string> { return this.items; }
}
const kept = new Names();
kept.put("a");
kept.mine().add("b");
kept.items.add("c");
console.log(kept.shout(), kept.items.size, kept.mine() === kept.items);
