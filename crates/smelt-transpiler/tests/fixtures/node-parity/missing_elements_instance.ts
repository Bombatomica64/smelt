// A body made for the types of one call tests an element that may not be there.
const isPromise = (value: any): value is Promise<any> => { if (!value) return false; if (!value.then) return false; return typeof value.then === "function"; };
const isFunction = (value: any): value is Function => !!(value && value.constructor && value.call && value.apply);
function pick<T, S extends T>(items: T[], at: number, keep: (value: T) => value is S): S | string {
  const row = items[at];
  if (!row) return "none";
  return keep(row) ? row : "refused";
}
function pickRow<T, S extends T>(table: Map<string, T>, key: string, keep: (value: T) => value is S): S | string {
  const row = table.get(key) as T;
  if (row) return keep(row) ? row : "refused";
  return "none";
}
function lead<T, S extends T>(items: T[], keep: (value: T) => value is S): S | string {
  const [row] = items;
  if (row) return keep(row) ? row : "refused";
  return "none";
}
function pop<T, S extends T>(items: T[], keep: (value: T) => value is S): S | string {
  const row = items.pop() as T;
  if (row) return keep(row) ? row : "refused";
  return "none";
}
function waits<T, S extends T>(items: T[], at: number, keep: (value: T) => value is S): S[] | string {
  const row = items[at];
  if (isPromise(row)) return "promise";
  if (isFunction(row)) return "function";
  if (typeof row === "undefined") return "undefined";
  return keep(row) ? [row] : "refused";
}
const two = (value: number[]): value is [number, number] => value.length === 2;
const one = (value: number): value is 1 => value === 1;
const rows = [[1, 2], [3]];
console.log(pick(rows, 0, two), pick(rows, 1, two), pick(rows, 2, two), pick([1, 2], 0, one), pick([1, 2], 7, one));
const table = new Map<string, number[]>([["a", [1, 2]], ["b", []]]);
console.log(pickRow(table, "a", two), pickRow(table, "b", two), pickRow(table, "z", two));
console.log(lead(rows, two), lead([] as number[][], two));
console.log(pop([[1, 2]], two), pop([] as number[][], two));
const jobs = [Promise.resolve(1)];
const anyJob = (value: Promise<number>): value is Promise<1> => true;
console.log(waits(rows, 0, two), waits(rows, 9, two), waits(jobs, 0, anyJob), waits(jobs, 4, anyJob), waits([1], 0, one), waits([1], 3, one));
const calls = [() => 1]; const anyCall = (value: () => number): value is () => 1 => true;
console.log(waits(calls, 0, anyCall), waits(calls, 2, anyCall));
