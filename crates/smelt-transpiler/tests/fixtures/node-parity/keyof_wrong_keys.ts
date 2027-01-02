// A write at a key that names no field is kept or throws: it is never lost in silence.
interface Row { id: number; name: string }
class Tank { level = 1; note = "n"; }
function set<K extends keyof Row>(row: Row, key: K, value: Row[K]): void { row[key] = value; }
function fill<K extends keyof Tank>(tank: Tank, key: K, value: Tank[K]): void { tank[key] = value; }
function read<K extends keyof Row>(row: Row, key: K): Row[K] | undefined { return row[key]; }
const keys = JSON.parse('["id","nope"]') as (keyof Row)[];
const names = JSON.parse('["level","nope"]') as (keyof Tank)[];
const row: Row = { id: 1, name: "a" };
const tank = new Tank();

function silent(write: () => void, seen: () => unknown, value: unknown): boolean {
  try { write(); } catch (error) { return !(error instanceof TypeError); }
  return seen() !== value;
}
for (const key of keys) console.log(silent(() => set(row, key, 5), () => read(row, key), 5));
for (const key of names) console.log(silent(() => fill(tank, key, 7), () => tank[key], 7));
console.log(row.id, row.name, tank.level, tank.note);

function inside(row: Row, key: keyof Row): boolean {
  try { row[key as "id"] = 9; } catch (error) { return error instanceof TypeError; }
  return read(row, key) === 9;
}
console.log(inside(row, keys[0]), inside(row, keys[1]), row.id);
// A record with a type parameter keeps it too.
interface Pair<T> { a: T; b: T }
function put<T>(pair: Pair<T>, key: keyof Pair<T>, value: T): void { pair[key] = value; }
const pair: Pair<number> = { a: 1, b: 2 };
for (const key of JSON.parse('["a","c"]') as (keyof Pair<number>)[]) put(pair, key, 7);
console.log(JSON.stringify(pair), Object.keys(pair).join());
// A compound write is one too: a field whose type has room for `undefined` gets the value, and
// for any other field the write is kept or throws.
interface Both { a: number; b: number }
interface Some { a?: number; b?: number }
function kept(write: () => void, names: () => string[], key: string): boolean {
  try { write(); } catch (error) { return error instanceof TypeError; }
  return names().includes(key);
}
function add(both: Both, key: keyof Both): void { both[key] += 1; }
function addTo(pair: Pair<number>, key: keyof Pair<number>): void { pair[key] += 1; }
function init(both: Both, key: keyof Both): void { both[key] ??= 1; }
function initIn(pair: Pair<number>, key: keyof Pair<number>): void { pair[key] ??= 1; }
function supply(some: Some, key: keyof Some): void { some[key] ??= 8; }
function supplyIn(pair: Pair<number | undefined>, key: keyof Pair<number>): void { pair[key] ??= 8; }
const both: Both = { a: 1, b: 2 };
const other: Pair<number> = { a: 1, b: 2 };
const some: Some = { a: 1 };
const open: Pair<number | undefined> = { a: 1, b: undefined };
for (const key of JSON.parse('["a","b","c"]') as (keyof Both)[]) {
  console.log(
    kept(() => add(both, key), () => Object.keys(both), key),
    kept(() => init(both, key), () => Object.keys(both), key),
    kept(() => addTo(other, key), () => Object.keys(other), key),
    kept(() => initIn(other, key), () => Object.keys(other), key),
  );
  supply(some, key);
  supplyIn(open, key);
}
console.log(both.a, both.b, other.a, other.b, JSON.stringify(some), JSON.stringify(open));
export {};
