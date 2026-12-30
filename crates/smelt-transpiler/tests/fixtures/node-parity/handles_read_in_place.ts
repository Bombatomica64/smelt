// Elements that are handles (text, functions, maps, sets, lists, untyped
// values), read into a name and used by value for the last time.
function texts(words: string[]): string {
  let all = "";
  for (let i = 0; i < words.length; i++) {
    const word = words[i]!;
    const longer = word + "-" + i;
    all = all + longer + word.length + (word === "b" ? "!" : "");
  }
  return all;
}
function lastText(words: string[]): string {
  const word = words[0]!;
  const text = word + "?";
  words[0] = "written";
  return text + words[0]!;
}
function functions(steps: ((n: number) => number)[]): number {
  let n = 1;
  for (const step of steps) {
    const held = step;
    n = held(step(n));
  }
  return n;
}
function maps(tables: Map<string, number>[]): string {
  let text = "";
  for (const table of tables) {
    const values = [...table.values()];
    text += values.join() + table.size;
  }
  const first = tables[0]!;
  const keys = Array.from(first.keys());
  tables[0] = new Map([["z", 9]]);
  return text + keys.join() + [...tables[0]!.values()].join();
}
function sets(groups: Set<string>[]): string {
  let text = "";
  for (const group of groups) {
    const members = [...group];
    text += members.join("|");
  }
  return text;
}
function nested(rows: number[][]): string {
  let total = 0;
  for (const row of rows) {
    for (const cell of row) total += cell;
    row.push(total);
  }
  const first = rows[0]!;
  const doubled = [...first, ...first];
  rows.pop();
  return total + ":" + doubled.join() + rows.length;
}
function untyped(values: unknown[]): string {
  let text = "";
  for (const value of values) {
    if (typeof value === "string") text += value + "s";
    else if (typeof value === "number") text += value + 1;
    else if (Array.isArray(value)) text += value.length;
    else text += String(value);
  }
  return text;
}
function kept(words: string[]): string[] {
  const out: string[] = [];
  for (const word of words) {
    if (word !== "b") out.push(word);
  }
  words.length = 0;
  return out;
}
interface Named { name: string; note?: string }
function notes(all: Named[]): string {
  let text = "";
  for (const each of all) {
    const note = each.note;
    text += each.name + (note === undefined ? "" : note + "!");
  }
  return text;
}
console.log(texts(["a", "b", "ccc"]), lastText(["first"]));
console.log(functions([(n) => n + 1, (n) => n * 3]));
console.log(maps([new Map([["a", 1], ["b", 2]]), new Map([["c", 3]])]));
console.log(sets([new Set(["x", "y"]), new Set(["z"])]));
console.log(nested([[1, 2], [3], []]));
console.log(untyped(["a", 1, [1, 2], null, undefined, true]));
console.log(kept(["a", "b", "c"]).join());
console.log(notes([{ name: "n" }, { name: "m", note: "hi" }]));
