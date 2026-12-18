// A dictionary or object handed to a generic parameter is the caller's object.
// Whether the parameter becomes a Rust generic (`T` below in `constant`,
// `idt`, `keep`, `touch`) or erases because its bound has no Rust rendering
// (`T extends Record<string, unknown>` in `setKey`), the callee's writes are
// the caller's, the caller's later writes are read through a handle the callee
// kept, and the two are `===`. Neither the caller's typed dictionary nor a
// closure's capture of it is copied to make the erasure fit. The program has
// no other erased slot: the erased type parameter alone must carry the live
// dictionary view.

function constant<const T>(value: T): () => T {
  return () => value;
}
function idt<T>(x: T): T {
  return x;
}
function keep<T>(x: T): T[] {
  return [x];
}
function touch<T>(value: T, f: (v: T) => void): T {
  f(value);
  return value;
}
function same<T>(a: T, b: T): boolean {
  return a === b;
}
function setKey<T extends Record<string, unknown>>(target: T, key: string, value: unknown): T {
  (target as Record<string, unknown>)[key] = value;
  return target;
}

// A held handle reads the caller's later writes.
const obj = {} as { a?: boolean };
const getObj = constant(obj);
const first = getObj();
obj.a = true;
console.log(first, first === obj, getObj() === obj);

// Writes through the callee's result are the caller's.
const shaped = { n: 1 };
const viaId = idt(shaped);
viaId.n = 2;
console.log(shaped, viaId === shaped);
const held = keep(shaped);
held[0].n = 3;
console.log(shaped, held[0] === shaped);
touch(shaped, (o) => {
  o.n += 1;
});
console.log(shaped.n);

const dict: Record<string, number> = { x: 1 };
const dictBack = idt(dict);
dictBack.y = 2;
console.log(dict, dictBack === dict, same(dict, dictBack));
const getDict = constant(dict);
dict.z = 3;
console.log(getDict(), getDict() === dict);

// A bound with no Rust rendering erases the parameter: the write still lands.
const rec: Record<string, number> = { a: 1 };
const recBack = setKey(rec, "b", 2);
console.log(rec, recBack === rec);

// An erased parameter's result and a closure's capture of the same record
// see one object.
const shared: Record<string, number> = { a: 1 };
const alias = setKey(shared, "b", 2);
shared["c"] = 3;
const read = (): number => (shared["b"] ?? 0) + (shared["c"] ?? 0);
console.log(read(), alias, alias === shared);
