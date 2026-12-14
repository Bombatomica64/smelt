// A named local bound to a list element (`const item = items[i]`) that is
// only looked at while it lives, next to locals whose list is written while
// they live: JavaScript's `item` keeps naming the object it read, whatever the
// code that runs meanwhile does to the array.

interface Item {
  name: string;
  value: number;
}

// es-toolkit's `countBy`: the element is only handed to the callback.
function countBy<T, K extends PropertyKey>(arr: readonly T[], mapper: (item: T, index: number, array: readonly T[]) => K): Record<K, number> {
  const result = {} as Record<K, number>;
  for (let i = 0; i < arr.length; i++) {
    const item = arr[i];
    const key = mapper(item, i, arr);
    result[key] = (result[key] ?? 0) + 1;
  }
  return result;
}

// Fields of the element read in place, no callback at all.
function weightedTotal(items: Item[]): number {
  let total = 0;
  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    total += item.value * item.name.length;
  }
  return total;
}

// The local lives across a callback some caller hands a closure that pushes
// to a captured alias of the list, and is read again after it.
function labelAll<T>(items: T[], before: (item: T, index: number) => void, label: (item: T) => string): string[] {
  const out: string[] = [];
  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    before(item, i);
    out.push(label(item));
  }
  return out;
}

// The local lives across a write to its own slot: it keeps the old element.
function rotateNames(items: Item[]): string {
  let names = "";
  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    items[i] = { name: item.name.toUpperCase(), value: item.value + 1 };
    names += item.name;
  }
  return names;
}

// The element is kept (pushed): it needs its own copy.
function keepPositive(items: Item[]): Item[] {
  const kept: Item[] = [];
  for (let i = 0; i < items.length; i++) {
    const item = items[i];
    if (item.value > 0) kept.push(item);
  }
  return kept;
}

const items: Item[] = [
  { name: "apple", value: 3 },
  { name: "kiwi", value: -1 },
  { name: "fig", value: 2 },
  { name: "plum", value: 3 },
];

const counts = countBy(items, (item) => (item.value > 0 ? "pos" : "neg"));
console.log(counts["pos"], counts["neg"]);
const byLength = countBy(items, (item, i, all) => (item.name.length + i < all.length + 2 ? "short" : "long"));
console.log(byLength["short"], byLength["long"]);
console.log(weightedTotal(items), weightedTotal([]));

const growing: Item[] = [{ name: "a", value: 1 }, { name: "b", value: 2 }];
const alias = growing;
console.log(
  labelAll(
    growing,
    (item, i) => {
      if (i < 2) alias.push({ name: item.name + "+", value: item.value * 10 });
    },
    (item) => item.name + "=" + item.value,
  ).join(","),
);
console.log(growing.length);

const rotating: Item[] = [{ name: "x", value: 1 }, { name: "y", value: 2 }];
console.log(rotateNames(rotating), rotating.map((item) => item.name + item.value).join(","));

console.log(keepPositive(items).map((item) => item.name).join(","));

// A suffix still needs indexed access. The element itself can be viewed.
function countSuffix<T>(arr: T[], matches: (item: T) => boolean): number {
  let total = 0;
  for (let i = 1; i < arr.length; i++) {
    const item = arr[i];
    if (matches(item)) total++;
  }
  return total;
}

function weightedSuffix(items: Item[]): number {
  let total = 0;
  for (let i = 1; i < items.length; i++) {
    const item = items[i];
    total += item.value * item.name.length;
  }
  return total;
}
console.log(countSuffix(items, item => item.value > 0), weightedSuffix(items));
