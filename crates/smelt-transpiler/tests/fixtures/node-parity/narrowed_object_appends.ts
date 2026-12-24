// `+=` on a place that another name has filled with an object since its test:
// the object's own text is joined, whichever arm of the union it is.
type Item = string | Promise<string>;
type Many = string | Map<string, number> | number[] | [number, string] | RegExp | (() => number);
type Tables = string | Map<string, number>;
type Names = string | Set<string>;

function onPromise(items: Item[], alias: Item[]): Item {
  if (typeof items[0] === "string") {
    alias[0] = Promise.resolve("x");
    items[0] += "!";
  }
  return items[0];
}
function onMany(items: Many[], alias: Many[], value: Many): Many {
  items[0] = "s";
  if (typeof items[0] === "string") {
    alias[0] = value;
    items[0] += "?";
  }
  return items[0];
}
function onTable(items: Tables[], alias: Tables[]): Tables {
  if (typeof items[0] === "string") {
    alias[0] = new Map([["k", 1]]);
    items[0] += ".";
  }
  return items[0];
}
function onNames(items: Names[], alias: Names[]): Names {
  if (typeof items[0] === "string") {
    alias[0] = new Set(["k"]);
    items[0] += ".";
  }
  return items[0];
}
const items: Item[] = ["a"];
console.log(onPromise(items, items));
const many: Many[] = ["s"];
console.log(onMany(many, many, [1, 2]), onMany(many, many, [3, "t"]), onMany(many, many, /ab/g));
const tables: Tables[] = ["s"];
console.log(onTable(tables, tables));
const names: Names[] = ["s"];
console.log(onNames(names, names));

const later = Promise.resolve(1);
function* counting(): Generator<number> {
  yield 1;
}
async function* streaming(): AsyncGenerator<number> {
  yield 1;
}
console.log("" + later, "" + counting(), "" + streaming());
