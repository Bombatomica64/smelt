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
