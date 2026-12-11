// A list element handed to a callback by reference while that callback writes
// the very list being read: JavaScript reads the element first, the callback
// sees that value, and every write is visible to the loop and to every alias.

interface Item {
  name: string;
  value: number;
}

function sumBy<T>(items: readonly T[], getValue: (item: T, index: number) => number): number {
  let result = 0;
  for (let i = 0; i < items.length; i++) {
    result += getValue(items[i], i);
  }
  return result;
}

function countWhere<T>(items: T[], keep: (item: T, index: number, all: T[]) => boolean): number {
  let count = 0;
  for (let i = 0; i < items.length; i++) {
    if (keep(items[i], i, items)) {
      count++;
    }
  }
  return count;
}

const plain: Item[] = [{ name: "a", value: 1 }, { name: "b", value: 2 }, { name: "c", value: 3 }];
console.log(sumBy(plain, (item) => item.value));

// The callback grows the array it is iterating; the bound is re-read each turn.
const grow: Item[] = [{ name: "a", value: 1 }, { name: "b", value: 2 }];
console.log(
  sumBy(grow, (item, i) => {
    if (i < 3) grow.push({ name: item.name + "!", value: item.value * 10 });
    return item.value;
  }),
);
console.log(grow.length, grow.map((x) => x.name).join(","));

// The callback overwrites the slot it was handed: its `item` keeps the old value.
const swap: Item[] = [{ name: "x", value: 5 }, { name: "y", value: 6 }];
console.log(
  sumBy(swap, (item, i) => {
    swap[i] = { name: "z", value: 100 };
    return item.value;
  }),
);
console.log(swap.map((x) => x.name + x.value).join(","));

// The callback shrinks the array through the alias it is handed.
const shrink: string[] = ["p", "q", "r", "s"];
console.log(
  countWhere(shrink, (word, i, all) => {
    if (i === 0) all.pop();
    return word !== "q";
  }),
);
console.log(shrink.join(","));

// An element read past the end, handed by reference, is the missing value.
const short: number[] = [7];
console.log(sumBy(short, (n, i) => (i === 0 ? n : 0)), sumBy([] as number[], (n) => n));

// The same loop, reached only from a caller whose closure writes a captured
// alias of the list: the write goes through the alias, not the argument.
function sumThroughAlias<T>(items: readonly T[], getValue: (item: T, index: number) => number): number {
  let result = 0;
  for (let i = 0; i < items.length; i++) {
    result += getValue(items[i], i);
  }
  return result;
}

function aliasInCaller(): void {
  const owned: Item[] = [{ name: "m", value: 1 }, { name: "n", value: 2 }];
  const alias = owned;
  console.log(
    sumThroughAlias(owned, (item, i) => {
      if (i < 2) alias.push({ name: item.name + "+", value: item.value + 1 });
      return item.value;
    }),
  );
  console.log(owned.map((x) => x.name).join(","));
}
aliasInCaller();

// A loop whose every caller hands it a callback that writes no list: the
// element is looked at in place.
function sumPure<T>(items: readonly T[], getValue: (item: T) => number): number {
  let result = 0;
  for (let i = 0; i < items.length; i++) {
    result += getValue(items[i]);
  }
  return result;
}
console.log(sumPure(plain, (item) => item.value * 2), sumPure([] as Item[], (item) => item.value));
