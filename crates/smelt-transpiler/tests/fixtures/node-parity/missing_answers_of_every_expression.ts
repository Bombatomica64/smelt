// A function hands an element that is not there on in every way an expression can.
type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
let calls = 0;
const log = (): number => ++calls;
function plain<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => items[at];
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("plain", plain(rows, 0, [7], false, two));
console.log("plain", plain(rows, 5, [7], false, two));
function bang<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => items[at]!;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("bang", bang(rows, 0, [7], false, two));
console.log("bang", bang(rows, 5, [7], false, two));
function andOther<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => (items[at] && items[at]);
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("andOther", andOther(rows, 0, [7], false, two));
console.log("andOther", andOther(rows, 5, [7], false, two));
function andFirst<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => (first && items[at]);
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("andFirst", andFirst(rows, 0, [7], false, two));
console.log("andFirst", andFirst(rows, 5, [7], false, two));
function comma<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => (log(), items[at]);
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("comma", comma(rows, 0, [7], false, two));
console.log("comma", comma(rows, 5, [7], false, two));
function field<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => ({ got: items[at] }).got;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("field", field(rows, 0, [7], false, two));
console.log("field", field(rows, 5, [7], false, two));
function fieldBang<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => ({ got: items[at]! }).got;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("fieldBang", fieldBang(rows, 0, [7], false, two));
console.log("fieldBang", fieldBang(rows, 5, [7], false, two));
function orOther<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => (items[at] || items[at]);
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("orOther", orOther(rows, 0, [7], false, two));
console.log("orOther", orOther(rows, 5, [7], false, two));
function chosen<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => (c ? items[at] : items[at]);
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("chosen", chosen(rows, 0, [7], false, two));
console.log("chosen", chosen(rows, 5, [7], false, two));
function tuple<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => ([items[at], 1] as [T, number])[0];
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("tuple", tuple(rows, 0, [7], false, two));
console.log("tuple", tuple(rows, 5, [7], false, two));
function spread<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => [...items.slice(at)][0];
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("spread", spread(rows, 0, [7], false, two));
console.log("spread", spread(rows, 5, [7], false, two));
function casted<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => (items[at] as unknown as T);
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("casted", casted(rows, 0, [7], false, two));
console.log("casted", casted(rows, 5, [7], false, two));
function fieldVar<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => { const box = { got: items[at] }; return box.got; };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("fieldVar", fieldVar(rows, 0, [7], false, two));
console.log("fieldVar", fieldVar(rows, 5, [7], false, two));
function fieldSet<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => { const box = { got: first }; box.got = items[at]; return box.got; };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("fieldSet", fieldSet(rows, 0, [7], false, two));
console.log("fieldSet", fieldSet(rows, 5, [7], false, two));
function destructured<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => { const { got } = { got: items[at] }; return got; };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("destructured", destructured(rows, 0, [7], false, two));
console.log("destructured", destructured(rows, 5, [7], false, two));
function reduced<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  let held: T = first;
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => items.slice(at).reduce((a, b) => a, items[at]);
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
console.log("reduced", reduced(rows, 0, [7], false, two));
console.log("reduced", reduced(rows, 5, [7], false, two));
