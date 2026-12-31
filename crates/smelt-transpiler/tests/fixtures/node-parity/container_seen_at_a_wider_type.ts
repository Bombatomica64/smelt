// A `Map` or `Set` at a slot of wider types is the same container there.
const narrow = new Map<string, number>([["one", 1]]);
const wide: Map<string, unknown> = narrow;
wide.set("two", 2);
console.log(narrow.size, narrow.get("two"), wide === narrow);
narrow.set("three", 3);
console.log(wide.size, wide.get("three"));
wide.delete("one");
console.log(narrow.size, narrow.has("one"), [...narrow.keys()].join());
wide.set("two", 22);
console.log(JSON.stringify([...narrow]), [...wide.values()].join());

const members = new Set<number>([1]);
const seen: Set<unknown> = members;
seen.add(2);
members.add(3);
console.log(members.size, members.has(2), seen.has(3), [...seen].join());
seen.delete(1);
console.log([...members].join());

// What the narrow type does not hold is still counted and found.
wide.set("name", "x");
seen.add("x");
console.log(narrow.size, narrow.has("name"), [...narrow.keys()].join(), wide.get("name"));
console.log(members.size, seen.has("x"), [...seen].join());
wide.delete("name");
console.log(narrow.size, narrow.get("three"), JSON.stringify([...narrow]));

// So is one held untyped, and seen typed again from there.
const held: any = narrow;
held.set("four", 4);
const again = held as Map<string, number>;
again.set("five", 5);
console.log(narrow.get("four"), narrow.get("five"), again === narrow, held.size);

function fill(target: Map<string, unknown>, key: string): number {
  target.set(key, target.size);
  return target.size;
}
console.log(fill(narrow, "six"), narrow.get("six"));
wide.clear();
console.log(narrow.size, again.size, held.size);
