// Named properties of the signature's own type: a key the program computes writes the field.
class Bag {
  [key: string]: number;
  size = 0;
  depth = 2;
}
interface Labels {
  [key: string]: string;
  title: string;
}
interface Mixed {
  [key: string]: number | string | (() => string);
  count: number;
  label: string;
  show: () => string;
}

function bump(bag: Bag, keys: string[]): number {
  let total = 0;
  for (const key of keys) {
    bag[key] = (bag[key] ?? 10) + 1;
    total += bag[key]! + bag.size;
  }
  return total;
}

const bag = new Bag();
console.log(bump(bag, ["size", "depth", "other", "size", "sizes", "siz", "", "é", "other"]));
console.log(bag.size, bag["depth"], bag, Object.keys(bag));
Object.assign(bag, { size: 40, extra: 1 });
console.log(bag.size, bag.extra, bag["size"]);
class Filled extends Bag {
  constructor(more: Record<string, number>) {
    super();
    Object.assign(this, more, { depth: 9 });
  }
}
const filled = new Filled({ size: 5, wide: 6 });
console.log(filled.size, filled["wide"], filled.depth, Object.keys(filled));
const view: Record<string, number> = bag;
view["size"] = 41;
console.log(bag.size, view["size"]);

const labels: Labels = { title: "t" };
for (const key of ["title", "sub"]) labels[key] = key.toUpperCase();
console.log(labels.title, labels["title"].length, labels, Object.values(labels));

const mixed: Mixed = { count: 1, label: "l", show: () => "shown" };
const read = (key: string): string => typeof mixed[key];
console.log(["count", "label", "show", "none"].map(read));
mixed["cou" + "nt"] = "many";
console.log(mixed.count);
mixed["cou" + "nt"] = 3;
console.log(mixed.count + 1);
export {};
