// The source asserts with `!` that what it returns is there. Where it is not,
// the return throws a `TypeError`; JavaScript hands `undefined` on.
type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
function answer(name: string, run: () => unknown): void {
  try { console.log(name, run()); } catch (error) { console.log(name, (error as Error).name); }
}
function found<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const last = (): T => items.find((_, j) => j === i)!;
  const row = last();
  if (row) return keep(row) ? row : "refused";
  return "none";
}
answer("found", () => found(rows, 0, [7], false, two));
answer("found", () => found(rows, 5, [7], false, two));

function popped<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const last = (): T => items.slice(i).pop()!;
  const row = last();
  if (row) return keep(row) ? row : "refused";
  return "none";
}
answer("popped", () => popped(rows, 0, [7], false, two));
answer("popped", () => popped(rows, 5, [7], false, two));

function placed<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const get = (at: number): T => items.at(at)!;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
answer("placed", () => placed(rows, 0, [7], false, two));
answer("placed", () => placed(rows, 5, [7], false, two));

function keyed<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const byKey = new Map<number, T>(items.map((item, n) => [n, item] as [number, T]));
  const get = (at: number): T => byKey.get(at)!;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
answer("keyed", () => keyed(rows, 0, [7], false, two));
answer("keyed", () => keyed(rows, 5, [7], false, two));

function shifted<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const get = (at: number): T => items.slice(at).shift()!;
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
answer("shifted", () => shifted(rows, 0, [7], false, two));
answer("shifted", () => shifted(rows, 5, [7], false, two));
