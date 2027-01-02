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
export {};
