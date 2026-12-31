// A new list and the one its items came from: what is put in an item is in both, what is put in the list is not.
interface Box<V> { value: V }

// The items are lists or records themselves, at the call.
function both<E>(rows: E[]): E[] { return rows.slice(); }
function newToOld<T>(rows: T[][], items: T[]): string {
  const made = both<T[]>(rows);
  made[0]!.push(items[items.length] as T);
  let said = "";
  for (const item of rows[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}
function oldToNew<T>(rows: T[][], items: T[]): string {
  const made = both<T[]>(rows);
  rows[0]!.push(items[items.length] as T);
  let said = "";
  for (const item of made[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}
function boxNewToOld<T>(rows: Box<T>[], items: T[]): string {
  const made = both<Box<T>>(rows);
  made[0]!.value = items[items.length] as T;
  const got = rows[0]!.value;
  return got === undefined ? "absent" : "there";
}
function boxOldToNew<T>(rows: Box<T>[], items: T[]): string {
  const made = both<Box<T>>(rows);
  rows[0]!.value = items[items.length] as T;
  const got = made[0]!.value;
  return got === undefined ? "absent" : "there";
}
console.log(newToOld([["a"]], ["a"]), oldToNew([["a"]], ["a"]));
console.log(boxNewToOld([{ value: "a" }], ["a"]), boxOldToNew([{ value: "a" }], ["a"]));
const rows: number[][] = [[1], [2]];
const made = both<number[]>(rows);
made[0]!.push(7); rows[1]!.push(8);
console.log(JSON.stringify(rows), JSON.stringify(made));
const boxes: Box<string>[] = [{ value: "x" }, { value: "y" }];
const again = both<Box<string>>(boxes);
again[0]!.value = "p"; boxes[1]!.value = "q";
console.log(JSON.stringify(boxes), JSON.stringify(again));

// The new list has a second name before it is returned.
interface Keep<V> { list: V[] }
function byField<T>(items: T[], from: T[], keep: Keep<T>): string {
  const made = items.slice();
  keep.list = made;
  keep.list.push(from[from.length] as T);
  let said = "";
  for (const item of made) said += item === undefined ? "absent " : "there ";
  return said + items.length;
}
function byClosure<T>(items: T[], from: T[]): string {
  const made = items.slice();
  const put = (): void => { made.push(from[from.length] as T); };
  put();
  let said = "";
  for (const item of made) said += item === undefined ? "absent " : "there ";
  return said + items.length;
}
function handed<T>(items: T[], from: T[], keep: Keep<T>): T[] {
  const made = items.slice();
  keep.list = made;
  keep.list.push(from[from.length] as T);
  return made;
}
function readsHanded<T>(items: T[], from: T[]): string {
  const keep: Keep<T> = { list: [] };
  const made = handed(items, from, keep);
  let said = "";
  for (const item of made) said += item === undefined ? "absent " : "there ";
  for (const item of keep.list) said += item === undefined ? "absent " : "there ";
  return said;
}
console.log(byField(["a"], ["b"], { list: [] }), byClosure(["a"], ["b"]));
console.log(readsHanded(["a"], ["b"]));

// The caller has the list at a wider element type.
function wideRows<T>(rows: T[][], from: T[]): string {
  const wide: (T | undefined)[][] = rows;
  const made = both<(T | undefined)[]>(wide);
  made[0]!.push(from[from.length]);
  let said = "";
  for (const item of rows[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}
function wideCall<T>(items: T[], from: T[]): string {
  const made = both<T | number>(items);
  made.push(from[from.length] as T);
  let said = "";
  for (const item of made) said += item === undefined ? "absent " : "there ";
  return said + items.length;
}
console.log(wideRows([["a"]], ["b"]), wideCall(["a"], ["b"]));

// A bare type parameter that something can be put in: by its bound, by a cast, by a function that casts it.
function bounded<U, R extends U[]>(rows: R[], items: U[]): string {
  const made = [rows[0]!];
  made[0]!.push(items[items.length] as U);
  let said = "";
  for (const item of rows[0]!) said += item === undefined ? "absent " : "there ";
  return said;
}
function boundedCopy<U, R extends { value: U }>(rows: R[], items: U[]): string {
  const made = rows.slice();
  made[0]!.value = items[items.length] as U;
  const got = rows[0]!.value;
  return got === undefined ? "absent" : "there";
}
function casted<T, U>(rows: T[], items: U[]): string {
  const made = rows.slice();
  const row = made[0] as unknown as U[];
  row.push(items[items.length] as U);
  let said = "";
  for (const item of rows[0] as unknown as U[]) said += item === undefined ? "absent " : "there ";
  return said;
}
function asList<T, U>(row: T): U[] { return row as unknown as U[]; }
function byCall<T, U>(rows: T[], items: U[]): string {
  const made = rows.slice();
  const row = asList<T, U>(made[0]!);
  row.push(items[items.length] as U);
  let said = "";
  for (const item of asList<T, U>(rows[0]!)) said += item === undefined ? "absent " : "there ";
  return said;
}
function asItself<T>(rows: T[], items: T[]): string {
  const made = rows.slice();
  const row = made[0] as unknown as T[];
  row.push(items[items.length] as T);
  let said = "";
  for (const item of rows[0] as unknown as T[]) said += item === undefined ? "absent " : "there ";
  return said;
}
console.log(bounded<string, string[]>([["a"]], ["b"]), boundedCopy<string, { value: string }>([{ value: "a" }], ["b"]));
const loose = (): unknown[] => ["a", 1];
console.log(casted<unknown[], unknown>([loose()], ["b", 1]), byCall<unknown[], unknown>([loose()], ["b", 1]));
console.log(asItself<unknown>([loose()], ["b", 1]));
