// Several reads of an optional one test proves present, and the reads that test
// does not cover.
type Link = { value: number; next?: Link; tags?: string[] };

function twice(source: Record<string, number> | null | undefined): number {
  if (source == null) {
    return -1;
  }
  let total = 0;
  for (const key of Object.keys(source)) {
    total += source[key];
  }
  return total + Object.keys(source).length;
}
console.log(twice(null), twice(undefined), twice({ a: 1, b: 2 }));

// The loop writes what it reads: each turn reads the new value.
function walk(start: Link | undefined): string {
  let node = start;
  let seen = "";
  while (node) {
    const tags = node.tags;
    seen += node.value + (tags ? tags.join("") + tags.length : "");
    node = node.next;
  }
  return seen;
}
console.log(walk(undefined) + "|", walk({ value: 1, next: { value: 2, tags: ["x", "y"], next: { value: 3 } } }));

// Proved on one path only: the other must not unwrap.
function either(xs: number[] | undefined, on: boolean): string {
  let out = "";
  if (on && xs) {
    out += xs.length + xs.join(",");
  } else {
    out += xs === undefined ? "absent" : "off" + xs.length;
  }
  if (xs) {
    out += ";" + xs[0] + xs.length;
  }
  return out;
}
console.log(either(undefined, true), either([4, 5], true), either([4, 5], false), either(undefined, false));

// A write between two reads.
function rewrite(xs: number[] | undefined): string {
  if (!xs) {
    return "none";
  }
  const before = xs.length + xs.join("");
  xs = before.length > 2 ? [7] : undefined;
  if (xs) {
    return before + xs.length + xs.join("");
  }
  return before + "gone";
}
console.log(rewrite(undefined), rewrite([1, 2]), rewrite([1]));

// The list handed on is the caller's.
function fill(xs: number[] | undefined): void {
  if (xs === undefined) {
    return;
  }
  xs.push(xs.length);
  xs.push(xs.length);
}
const mine = [9];
fill(mine);
fill(undefined);
console.log(mine.join(","));

function sum(source: Record<string, number> | null): number {
  if (source === null) {
    return -1;
  }
  let total = 0;
  for (const key of Object.keys(source)) {
    total += source[key];
  }
  return total;
}
console.log(sum(null), sum({}), sum({ a: 3, b: 4 }));
