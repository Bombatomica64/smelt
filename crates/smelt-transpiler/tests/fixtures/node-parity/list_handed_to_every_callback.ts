// The list a library function hands its callback for every element is one array,
// whichever element type each side sees.
type Row = { id: number; tag: string };

function implementation(
  data: readonly unknown[],
  callback: (value: unknown, index: number, all: readonly unknown[]) => unknown,
): unknown[] {
  const out: unknown[] = [];
  for (let index = 0; index < data.length; index++) {
    out.push(callback(data[index], index, data));
  }
  return out;
}

function growing(
  data: unknown[],
  callback: (value: unknown, index: number, all: unknown[]) => unknown,
  extra: unknown,
): unknown[] {
  const out: unknown[] = [];
  const turns = data.length;
  for (let index = 0; index < turns; index++) {
    out.push(callback(data[index], index, data));
    if (index === 0) data.push(extra);
    if (index === 1) data[0] = extra;
    if (index === 2) data.reverse();
  }
  return out;
}

function two(
  left: unknown[],
  right: unknown[],
  callback: (all: unknown[]) => unknown,
): unknown[] {
  return [callback(left), callback(right), callback(left), callback(right), callback(left)];
}

function start<T>(data: T[], callback: (value: T, index: number, all: T[]) => Promise<T>, extra: T): Promise<T>[];
function start(
  data: unknown[],
  callback: (value: unknown, index: number, all: unknown[]) => Promise<unknown>,
  extra: unknown,
): Promise<unknown>[] {
  const out: Promise<unknown>[] = [];
  const turns = data.length;
  for (let index = 0; index < turns; index++) {
    out.push(callback(data[index], index, data));
    data.push(extra);
  }
  return out;
}

function visit<T, R>(data: readonly T[], callback: (value: T, index: number, all: readonly T[]) => R): R[] {
  return implementation(data, callback as (value: unknown, index: number, all: readonly unknown[]) => unknown) as R[];
}
function grow<T, R>(data: T[], callback: (value: T, index: number, all: T[]) => R, extra: T): R[] {
  return growing(data, callback as (value: unknown, index: number, all: unknown[]) => unknown, extra) as R[];
}
function both<T, R>(left: T[], right: T[], callback: (all: T[]) => R): R[] {
  return two(left, right, callback as (all: unknown[]) => unknown) as R[];
}

// The same array each time.
const seen: (readonly number[])[] = [];
visit([4, 5, 6], (_value, _index, all) => { seen.push(all); return 0; });
console.log(seen.length, seen[0] === seen[1], seen[1] === seen[2], seen[2].join());

// The callback reads what the function wrote between two of its calls.
console.log(grow([1, 2, 3, 4], (value, index, all) => `${value}@${index}:${all.join("")}`, 9));
console.log(grow([{ id: 1, tag: "a" }, { id: 2, tag: "b" }, { id: 3, tag: "c" }, { id: 4, tag: "d" }],
  (value: Row, _index, all) => value.tag + "/" + all.map((row) => row.tag).join(""), { id: 9, tag: "z" }));

// The function, and the next callback, read what a callback wrote.
const numbers = [1, 2, 3];
console.log(grow(numbers, (value, index, all) => {
  if (index === 0) all.push(70);
  if (index === 1) all[2] = 80;
  if (index === 2) all.pop();
  return value * 10 + all.length;
}, 5), numbers.length);

// Two lists take turns through one callback.
const left = [1, 2];
const right = [10];
console.log(both(left, right, (all) => { all.push(all.length); return all.join("+"); }));

// A callback calls the function again, with the same list and with another.
const outer = [1, 2, 3];
console.log(visit(outer, (value, _index, all) =>
  visit(all, (inner, at, same) => inner * value + at + same.length)
    .concat(visit([value], (inner, _at, other) => inner + other.length)).join()));

// A callback keeps the list, and reads later writes to it.
let kept: string[] = [];
grow(["x", "y", "z"], (value, index, all) => { if (index === 1) kept = all; return value; }, "w");
console.log(kept.join());
kept.push("late");
console.log(kept.length, kept[kept.length - 1]);

// Functions in the list.
const calls = [() => 1, () => 2, () => 3];
console.log(visit(calls, (call, index, all) => call() + all[(index + 1) % all.length]()));

// A callback that throws leaves the list as it wrote it.
const thrown = [1, 2, 3];
try {
  grow(thrown, (value, index, all) => {
    all[index] = -value;
    if (index === 1) throw new Error("stop at " + all.length);
    return value;
  }, 6);
} catch (error) {
  console.log((error as Error).message);
}

// A promise reads the list when it goes on.
async function later(): Promise<void> {
  const list = [1, 2, 3];
  const promises = grow(list, async (value, index, all) => {
    const before = all.length;
    await null;
    return `${value}:${index}:${before}:${all.length}`;
  }, 4);
  console.log(await Promise.all(promises), list.length);
  const names = ["p", "q"];
  const answers = start(names, async (value, index, all) => {
    const before = all.join("");
    all[index] = value + "!";
    await null;
    return `${value}:${before}:${all.join("")}`;
  }, "e");
  console.log(await Promise.all(answers), names.join());
}
later();
