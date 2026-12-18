// An unannotated empty object literal is one object of known, empty, layout:
// its own record with no field, wherever every use keeps it typed
// (`literal_record_uses`). A use that observes or grows its key set keeps the
// dictionary.

// Typed: identity, printing, JSON, a generic slot and an `object` slot.
const plain = {};
const alias = plain;
console.log(alias === plain, plain, JSON.stringify(plain));
function keep<T>(value: T): T {
  return value;
}
console.log(keep(plain) === plain);
function count(o: object): number {
  return Object.keys(o).length;
}
console.log(count(plain));
// A property holding an empty literal.
const holder = { inner: {}, n: 1 };
console.log(holder, JSON.stringify(holder), holder.inner);

// Key-set uses keep the dictionary.
const empty = {};
console.log(Object.keys(empty), "a" in empty);
const spread = { ...empty, b: 2 };
console.log(spread);

// `Object.assign` writes into its target: an empty literal, a record literal
// and a dictionary all gain the keys.
const grown = {};
Object.assign(grown, { a: 1 });
console.log(grown, Object.keys(grown));
const g = { x: 1, s: "a" };
Object.assign(g, { a: 1 });
console.log(g, Object.keys(g));
const bag: Record<string, unknown> = { k: true };
Object.assign(bag, { n: 2 });
console.log(bag);
