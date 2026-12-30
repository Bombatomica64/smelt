// What a function given as a value may put in the lists it is called with.
type Keep<T, S extends T> = (value: T) => value is S;
type Fill<T> = (into: T[], from: T[], at: number) => T;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
const fill = <T,>(into: T[], from: T[], at: number): T => {
  into.push(from[at]);
  return from[0];
};

function filled<T, S extends T>(items: T[], at: number, put: Fill<T>, keep: Keep<T, S>): S | string {
  const found: T[] = [];
  put(found, items, at);
  for (const row of found) {
    if (row) return keep(row) ? row : "refused";
    return "none";
  }
  return "empty";
}
console.log("filled", filled(rows, 0, fill, two), filled(rows, 1, fill, two));

function told<T>(items: T[], at: number, put: Fill<T>): string {
  const found: T[] = [];
  put(found, items, at);
  for (const row of found) return row === undefined ? "none" : "there";
  return "empty";
}
console.log("told", told(rows, 0, fill), told(rows, 5, fill));

// An argument of no type says nothing of the function it is given to.
function folded<T>(next: (kept: T, note: unknown) => T, first: T): T {
  let kept = first;
  kept = next(kept, "again");
  return next(kept, null);
}
console.log("folded", folded((kept: string, note) => kept + String(note), "x"));

// One that answers nothing fills a list all the same, called here or by a list method.
type Put<T> = (into: T[], from: T[], at: number) => void;
const put = <T,>(into: T[], from: T[], at: number): void => {
  into.push(from[at]);
};
function quiet<T>(items: T[], at: number, fills: Put<T>): string {
  const found: T[] = [];
  fills(found, items, at);
  for (const row of found) return row === undefined ? "none" : "there";
  return "empty";
}
const putAt = <T,>(items: T[], at: number): string => quiet(items, at, put);
console.log("quiet", putAt(rows, 0), putAt(rows, 5));

type Visit<T> = (row: T, index: number, all: T[]) => void;
const grow = <T,>(row: T, index: number, all: T[]): void => {
  if (index === 0) all.push(all[9]);
};
function visited<T>(items: T[], visit: Visit<T>): string {
  const found = items.slice();
  found.forEach(visit);
  const last = found[found.length - 1];
  return last === undefined ? "none" : "there";
}
const grownBy = <T,>(items: T[]): string => visited(items, grow);
console.log("visited", grownBy(rows));

// A generic function called with lists of no type puts in them what it reads.
function untyped(items: unknown[], at: number, fills: (into: unknown[], from: unknown[], at: number) => void): string {
  const found: unknown[] = [];
  fills(found, items, at);
  for (const row of found) return row === undefined ? "none" : "there";
  return "empty";
}
const words: (into: string[], from: string[], at: number) => void = put;
console.log("untyped", untyped(rows, 0, put), untyped(rows, 5, put), typeof words);

// One made here that puts something in a list it is given puts it in that very list.
function grown<T>(items: T[]): string {
  const found = items.slice();
  found.forEach((row, index, all) => {
    if (index === 0) all.push(all[9]);
  });
  return found[found.length - 1] === undefined ? "none" : "there";
}
function added<T>(items: T[], at: number): string {
  const found: T[] = [];
  const add = (into: T[]): void => {
    into.push(items[at]);
  };
  add(found);
  for (const row of found) return row === undefined ? "none" : "there";
  return "empty";
}
console.log("grown", grown(rows), "added", added(rows, 0), added(rows, 5));

// A generic function given at a known type to one that keeps its own type parameter untyped hands on what it reads.
type Putting<T> = (into: T[], from: T[], at: number) => void;
type Filling<T> = (into: T[], from: T[], at: number) => T;
const putting = <T,>(into: T[], from: T[], at: number): void => {
  into.push(from[at]);
};
const filling = <T,>(into: T[], from: T[], at: number): T => {
  into.push(from[at]);
  return from[0];
};
function putBy<T>(items: T[], at: number, fills: Putting<T>): string {
  const found: T[] = [];
  fills(found, items, at);
  for (const row of found) return row === undefined ? "none" : "there";
  return "empty";
}
function filledBy<T>(items: T[], at: number, fills: Filling<T>): string {
  const found: T[] = [];
  fills(found, items, at);
  for (const row of found) return row === undefined ? "none" : "there";
  return "empty";
}
console.log("known", putBy(["a"], 0, putting), putBy(["a"], 5, putting), putBy([[1]], 5, putting));
console.log("known", filledBy(["a"], 0, filling), filledBy(["a"], 5, filling), filledBy([{ name: "n" }], 5, filling));
