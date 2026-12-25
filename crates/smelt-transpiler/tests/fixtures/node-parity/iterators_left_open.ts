// The iterators of arrays, maps, sets and strings have no `return()`: a loop
// left early or a destructuring leaves them where they are.
const list: number[] = [1, 2, 3, 4, 5, 6];
const map = new Map<string, number>([["a", 1], ["b", 2], ["c", 3], ["d", 4]]);
const set = new Set<number>([10, 20, 30, 40]);

const listItems = list.values();
for (const item of listItems) if (item === 2) break;
console.log(listItems.next().value);
const [fourth] = listItems;
console.log(fourth, listItems.next().value, [...listItems].join(), listItems.next().done);

const keys = map.keys();
for (const key of keys) if (key === "a") break;
console.log(keys.next().value);
const [third] = keys;
console.log(third, [...keys].join());

const members = set.values();
const [ten] = members;
for (const member of members) if (member === 20) break;
console.log(ten, members.next().value, members.next().value, members.next().done);
set.add(50);
console.log(members.next().done, set.size);

const letters = "wxyz"[Symbol.iterator]();
const [w] = letters;
console.log(w, letters.next().value, [...letters].join(""));

function firstOver(source: IterableIterator<number>, limit: number): number {
  for (const value of source) if (value > limit) return value;
  return -1;
}
const scanned = list.values();
console.log(firstOver(scanned, 1), firstOver(scanned, 1), firstOver(scanned, 9));

const thrown = list.values();
try {
  for (const value of thrown) if (value === 3) throw new Error("three");
} catch (error) {
  console.log((error as Error).message, thrown.next().value);
}

// Every collection answers its own iterator.
console.log(map[Symbol.iterator]().next().value?.join(), set[Symbol.iterator]().next().value);

// A generator is different: leaving the loop closes it.
function* counted(): Generator<number> {
  yield* list.values();
}
const generated = counted();
for (const value of generated) if (value === 2) break;
console.log(generated.next().done);
console.log([...counted()].join());

// What is made from an iterator is a new array, not the one it walks.
const copied = Array.from(list.values());
const spread = [...list.values()];
copied.push(7);
spread.pop();
console.log(list.length, copied.length, spread.length);

const doubled = Array.from(list.values(), (value) => value * 2);
console.log(doubled.join(), Array.from(list.keys(), (index) => index + 1).join());
console.log(Object.fromEntries(["p", "q"].entries())[1]);
console.log(new Map(["p", "q"].entries()).size, new Set([1, 1, 2].values()).size);

// Objects come out as the array's own.
const boxes = [{ n: 1 }, { n: 2 }];
for (const [index, box] of boxes.entries()) box.n += index * 10;
const step = boxes.values().next();
if (!step.done) step.value.n = 5;
console.log(boxes.map((box) => box.n).join());

// Nested walks and a `continue`.
let crossed = "";
for (const [i, a] of ["a", "b", "c"].entries()) {
  if (i === 1) continue;
  for (const j of ["x", "y"].keys()) crossed += `${a}${i}${j} `;
}
console.log(crossed.trim());

// An array that may be absent, and one of a wider element type.
const maybe: string[] | undefined = list.length > 3 ? ["m"] : undefined;
console.log(maybe?.values().next().value);
const mixed: (string | number)[] = [1, "two"];
for (const [index, item] of mixed.entries()) console.log(index, typeof item);
const wide = mixed.values();
wide.next();
console.log(wide.next().value, mixed.length);
function firstOf<T>(items: readonly T[]): T | undefined {
  const step = items.values().next();
  return step.done ? undefined : step.value;
}
console.log(firstOf(["g", "h"]), firstOf([]));
