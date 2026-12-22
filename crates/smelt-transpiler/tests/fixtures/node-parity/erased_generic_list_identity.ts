// A typed list handed to a generic function that keeps its type parameter
// erased (each callee reads a `T` into a template string, which Smelt cannot
// do on a Rust generic) is the caller's own array: writes from either side,
// however long the callee keeps it, are seen by the other.

function pushVia<T>(items: T[], extra: T): number {
  void `${extra}`;
  items.push(extra);
  return items.length;
}

function same<T>(items: T[]): T[] {
  void `${items[0]}`;
  return items;
}

function keep<T>(items: T[]): { push: (item: T) => void; size: () => number; at: (index: number) => T } {
  void `${items[0]}`;
  return {
    push: (item: T) => {
      items.push(item);
    },
    size: () => items.length,
    at: (index: number) => items[index],
  };
}

function cut<T>(items: T[], from: number, count: number): T[] {
  void `${items[0]}`;
  return items.splice(from, count);
}

function shorten<T>(items: T[], length: number): void {
  void `${items[0]}`;
  items.length = length;
}

function each<T>(items: T[], visit: (item: T) => void): number {
  let seen = 0;
  for (const item of items) {
    void `${item}`;
    visit(item);
    seen += 1;
  }
  return seen;
}

function setFirst<T>(items: T[], value: T): void {
  void `${value}`;
  items[0] = value;
}

function reverseIt<T>(items: T[]): void {
  void `${items[0]}`;
  items.reverse();
}

function smuggle<T>(items: T[]): number {
  const loose: unknown[] = items;
  loose.push("text");
  return items.length;
}

function lengthOf(items: number[]): number {
  return items.length;
}

// Writes from both sides, interleaved, while the callee holds the array.
const nums = [1, 2];
const held = keep(nums);
nums.push(3);
held.push(4);
nums[0] = 10;
held.push(5);
console.log("interleaved", nums.join(","), held.size(), held.at(0));

// One array held by two callees at once.
const shared = [1];
const first = keep(shared);
const second = keep(shared);
first.push(2);
second.push(3);
shared.push(4);
console.log("held twice", shared.join(","), first.size(), second.size(), second.at(1));

// Typed, through the erased generic, and back to typed: one array.
const chain = [1, 2];
const back = same(chain);
back.push(3);
pushVia(back, 4);
console.log("chain", chain.join(","), back === chain, same(back) === chain);

// A write during iteration, from a callback, to the other side.
const walked = [1, 2, 3];
const visits = each(walked, (item) => {
  if (item < 3) {
    walked.push(item * 10);
  }
});
console.log("write while iterating", visits, walked.join(","));

// splice and length through the erased side, sort through the typed side.
const spliced = [5, 1, 4, 2, 3];
const removed = cut(spliced, 1, 2);
console.log("splice", spliced.join(","), removed.join(","));
shorten(spliced, 2);
console.log("length", spliced.length, spliced.join(","));
const sortedLater = [3, 1, 2];
const sortHolder = keep(sortedLater);
sortedLater.sort((a, b) => a - b);
console.log("typed sort seen by the holder", sortHolder.at(0), sortHolder.at(2));

// An index store and an in-place reverse through the erased side.
const stored = [1, 2, 3];
setFirst(stored, 7);
reverseIt(stored);
console.log("index store and reverse", stored.join(","));

// A list held in a record's field.
interface Box { items: number[]; name: string }
const box: Box = { items: [1, 2], name: "b" };
const boxHolder = keep(box.items);
pushVia(box.items, 5);
boxHolder.push(6);
console.log("list in a record", box.items.join(","), boxHolder.size());

// Lists of records and strings.
interface Pt { x: number }
const pts: Pt[] = [{ x: 1 }];
const ptHolder = keep(pts);
const p: Pt = { x: 2 };
ptHolder.push(p);
p.x = 3;
console.log("records", pts.length, pts[1] === p, pts[1].x);
const words = ["a"];
pushVia(words, "b");
console.log("strings", words.join(""));
