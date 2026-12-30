type Row = { name: string; cells: { text: string }[] };
function lastName(xs: Row[]): string {
  let out = xs[0].name;
  for (const x of xs) out = x.name;
  return out + out.length;
}
function last(xs: Row[]): Row {
  let out = xs[0];
  for (const x of xs) out = x;
  return out;
}
function lastCell(xs: Row[]): string {
  let out = xs[0].cells[0];
  for (const x of xs) out = x.cells[x.cells.length - 1];
  return out.text + out.text.length;
}
function before(xs: Row[]): string {
  let all = "", prev = xs[0].name;
  for (const x of xs) { all += prev + ">" + x.name + ";"; prev = x.name; }
  return all;
}
function lastOf<T>(xs: T[]): T {
  let out = xs[0];
  for (const x of xs) out = x;
  return out;
}
type Pair = [string, string];
function lastLeft(xs: Pair[]): string {
  let out = xs[0][0];
  for (const x of xs) out = x[0];
  return out + out.length;
}
function lastOr(xs: Pair[], none: Pair): string {
  let out = none;
  for (const x of xs) out = x;
  return out[0] + out[1] + out[0].length;
}
const rows: Row[] = [1, 2, 3].map((n) => ({ name: "r" + n, cells: [{ text: "a" + n }, { text: "b" + n }] }));
console.log(lastName(rows), last(rows).name, lastCell(rows), before(rows));
console.log(lastOf(["p", "q"]), lastOf([3, 4]), lastLeft([["l", "r"], ["m", "s"]]));
console.log(lastOr([["l", "r"], ["m", "s"]], ["n", "o"]), lastOr([], ["n", "o"]));
// The list may be written once the loop is over, which may not have run.
function lastKnown(items: unknown[], first: unknown): string {
  const held: unknown[] = [];
  held.push(items[0], items[1]);
  let row: unknown = first;
  for (const one of held) row = one;
  return String(row ?? "none");
}
function lastTyped<T>(items: T[], first: T, show: (item: T) => string): string {
  let row: T = first;
  for (const one of items) row = one;
  return show(row);
}
function lastText(items: string[], first: string, show: (item: string) => string): string {
  let row = first;
  for (const one of items) row = one;
  const text = show(row);
  items.push(text);
  return text;
}
// Kept from an earlier turn while the loop goes on.
function chosen(items: unknown[], first: unknown): string {
  let row: unknown = first;
  for (const one of items) if (typeof one === "string") row = one;
  return String(row ?? "none");
}
function longest(items: string[], first: string): string {
  let row = first;
  for (const one of items) if (one.length > row.length) row = one;
  items.push(row);
  return row + items.length;
}
function beforeEach(items: string[]): string {
  let previous = "start";
  let all = "";
  for (const one of items) {
    all += previous + ">" + one + ";";
    previous = one;
  }
  items.length = 0;
  return all + previous;
}
function branch(items: unknown[], first: unknown, wants: boolean): string {
  let row: unknown = first;
  if (wants) {
    const one = items[0];
    row = one;
  }
  return String(row ?? "none");
}
function twice(items: unknown[], more: unknown[], first: unknown): string {
  let row: unknown = first;
  for (const one of items) row = one;
  for (const other of more) row = other;
  return String(row ?? "none");
}
class Loud {
  constructor(private from: unknown[]) {}
  toString(): string {
    this.from.length = 0;
    this.from.push("gone");
    return "loud";
  }
}
function writes(items: unknown[], first: unknown): string {
  let row: unknown = first;
  for (const one of items) row = one;
  return String(row) + items.length;
}
const typed = (item: string): string => item + "!";
console.log(lastKnown(["a", "b"], "c"), lastKnown([undefined, null], "c"));
console.log(lastTyped(["a", "b"], "c", typed), lastTyped([], "c", typed));
console.log(lastText(["a", "b"], "c", typed), lastText([], "c", typed));
console.log(chosen(["a", 1], "c"), chosen([1], "c"), chosen([], "c"));
console.log(longest(["a", "bbb", "cc"], ""), longest([], "x"));
console.log(beforeEach(["a", "b"]), beforeEach([]));
console.log(branch(["a"], "c", true), branch(["a"], "c", false), branch([], "c", true));
console.log(twice(["a"], ["b"], "c"), twice(["a"], [], "c"), twice([], [], "c"));
const loud: unknown[] = [1, 2];
loud.push(new Loud(loud));
console.log(writes(loud, "c"), writes([], "c"));
