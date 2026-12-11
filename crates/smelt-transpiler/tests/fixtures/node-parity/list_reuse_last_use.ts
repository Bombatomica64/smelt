// A new array built from an array read for the last time: `[...a]`,
// `[...a, x]`, `a.concat(b)`, `a.slice(i)`, `a.with(i, v)`. Whether or not the
// source is still reachable through another name, the new array and every
// other name agree with Node: an alias keeps the source's elements, and a
// write to either array never shows through the other.

type Item = { name: string; tags: string[] };

function appendAll(names: string[], extra: string[]): string[] {
  let acc: string[] = [];
  for (const name of names) {
    acc = [...acc, name.toUpperCase()];
  }
  return [...acc, ...extra];
}

function shiftLeft(items: Item[], n: number): Item[] {
  const head = items.slice(n);
  const tail = items.slice(0, n);
  return [...head, ...tail];
}

function relabel(items: Item[], index: number, name: string): Item[] {
  const copy = items.slice();
  const fresh: Item = { name, tags: [] };
  return copy.with(index, fresh);
}

// Sole handle: every intermediate dies at the new array's construction.
console.log(appendAll(["a", "b", "c"], ["z"]).join(","));
const items: Item[] = [
  { name: "p", tags: ["x"] },
  { name: "q", tags: [] },
  { name: "r", tags: ["y", "z"] },
];
console.log(shiftLeft(items, 1).map((item) => item.name).join(","));
console.log(relabel(items, 0, "P").map((item) => item.name).join(","));
console.log(items.map((item) => item.name).join(","));

// Aliased through a second binding: the spread is `source`'s last read, but
// `alias` still names the same array.
const source = ["one", "two"];
const alias = source;
const grown = [...source, "three"];
grown[0] = "ONE";
alias.push("tail");
console.log(grown.join(","), alias.join(","));

// Aliased through an object field and a closure.
const holder = { list: ["h1", "h2"] };
const held = holder.list;
const concatenated = held.concat(["h3"]);
concatenated.pop();
console.log(concatenated.join(","), holder.list.join(","));

function capture(): () => string[] {
  const kept = ["c1", "c2", "c3"];
  const reader = () => kept;
  const sliced = kept.slice(1);
  sliced.push("c4");
  return () => [...reader(), ...sliced];
}
console.log(capture()().join(","));

// Aliased through a Map value and an outer array.
const byKey = new Map<string, number[]>();
const values = [1, 2, 3];
byKey.set("k", values);
const doubled = [...values, 4];
doubled[1] = 20;
console.log(doubled.join(","), byKey.get("k")!.join(","));

const outer: number[][] = [];
const inner = [5, 6];
outer.push(inner);
const replaced = inner.with(0, 50);
console.log(replaced.join(","), outer[0].join(","));

// Seen through an `unknown[]` view of the same array: the view still reads
// every element, including one written just before the last typed read.
function viaUnknown(): string {
  const typed = [7, 8];
  const erased: unknown[] = typed;
  typed.push(9);
  const copied = [...typed];
  copied.push(10);
  return `${copied.join(",")} ${erased.length} ${erased.join(",")}`;
}
console.log(viaUnknown());

// The new array is a new identity even when it took the old buffer over.
function identity(): boolean {
  const first = [1, 2];
  const witness = [first];
  const second = [...witness[0]];
  return second === witness[0];
}
console.log(identity());

// The source is reached again after the copy in a loop (a loop-carried
// value is never a last read on the back edge).
let rolling = [0];
const history: number[][] = [];
for (let step = 1; step <= 3; step++) {
  history.push(rolling);
  rolling = [...rolling, step];
}
console.log(history.map((entry) => entry.join("")).join("|"), rolling.join(""));

// A function value called with a spread of a list read for the last time:
// the argument vector is built from both operands, which stay intact.
type Branch =
  | ((value: unknown, ...extra: unknown[]) => number)
  | { run: (value: unknown, ...extra: unknown[]) => number };
function invoke(branch: Branch, value: unknown, ...extra: unknown[]): number {
  return typeof branch === "function" ? branch(value, ...extra) : branch.run(value, ...extra);
}
const extraValues: unknown[] = [2, "x"];
console.log(
  invoke((first, ...rest) => rest.length + (first === 1 ? 10 : 0), 1, ...extraValues),
  invoke({ run: (first, ...rest) => rest.length }, 4, 5, 6),
  extraValues.length,
);
