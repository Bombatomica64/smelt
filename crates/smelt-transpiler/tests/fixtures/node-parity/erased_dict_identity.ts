// A JavaScript dictionary handed to an `any`, `unknown` or
// `Record<PropertyKey, unknown>` parameter is the caller's object: writes
// through the parameter are the caller's, later writes by the caller are read
// through a held handle, and two handles on it are `===`.

function assignAny(target: any, key: PropertyKey, value: any): void {
  target[key] = value;
}
function assignRecord(target: Record<PropertyKey, unknown>, key: string, value: unknown): void {
  target[key] = value;
}
function removeAny(target: any, key: string): void {
  delete target[key];
}
function hold(target: unknown): () => string {
  return () => JSON.stringify(target);
}
function same(left: any, right: unknown): boolean {
  return left === right;
}

// Writes through each kind of parameter land on the caller's dictionary.
const scores: Record<string, number> = { ann: 1 };
assignAny(scores, "bob", 2);
assignRecord(scores, "cy", 3);
console.log(JSON.stringify(scores), Object.keys(scores).join(","));
console.log(scores.bob + scores.cy);

// A held erased handle reads the caller's later writes and deletions.
const view = hold(scores);
scores.dee = 4;
delete scores.ann;
console.log(view());
removeAny(scores, "bob");
console.log(JSON.stringify(scores), "bob" in scores);

// Identity: the dictionary erased twice is one object.
console.log(same(scores, scores));
const erased: unknown = scores;
console.log(same(erased, scores), erased === (scores as unknown));

// Narrowed back, the erased handle is the dictionary itself.
const back = erased as Record<string, number>;
back.eve = 5;
console.log(scores.eve, back === scores);

// A value of another type written through `any` is the object's (JavaScript
// does not check the write): the object's own serialization lists it, and the
// typed entries keep theirs. (A typed read of it, such as `Object.keys` of the
// `Record<string, number>`, is outside the subset: the dictionary's declared
// value type cannot hold it.)
const counts: Record<string, number> = { a: 1 };
assignAny(counts, "label", "text");
assignAny(counts, "b", 2);
console.log(JSON.stringify(counts), counts.a + counts.b);

// Dictionaries of strings, booleans and records.
const names: Record<string, string> = {};
assignAny(names, "first", "Ada");
const flags: Record<string, boolean> = {};
assignRecord(flags, "on", true);
interface Point { x: number; y: number }
const points: Record<string, Point> = {};
assignAny(points, "origin", { x: 0, y: 0 });
console.log(JSON.stringify(names), JSON.stringify(flags), JSON.stringify(points), points.origin.x);

// A generic dictionary built through an `any` helper (es-toolkit's compat
// `zipObject` fills `{} as Record<K, V>` through `assignValue(object: any)`).
function zipObject<K extends PropertyKey, V>(keys: K[], values: V[]): Record<K, V> {
  const result = {} as Record<K, V>;
  for (let i = 0; i < keys.length; i++) {
    assignAny(result, keys[i], values[i]);
  }
  return result;
}
const zipped = zipObject(["a", "b", "c"], [1, 2, 3]);
console.log(JSON.stringify(zipped), zipped.b);

// An object literal and a class instance at the same parameter.
const literal = { n: 1 };
assignAny(literal, "n", 7);
class Counter { count = 0; }
const counter = new Counter();
assignAny(counter, "count", 9);
console.log(literal.n, counter.count);

// Symbol keys are the dictionary's own properties through every view.
const tag = Symbol("tag");
const tagged: Record<PropertyKey, number> = { [tag]: 1, plain: 2 };
assignAny(tagged, "more", 3);
const seen = hold(tagged);
function symbolCount(target: any): number {
  return Object.getOwnPropertySymbols(target).length;
}
function readSymbol(target: any, key: symbol): unknown {
  return target[key];
}
console.log(symbolCount(tagged), readSymbol(tagged, tag), Object.keys(tagged).join(","), seen());
assignAny(tagged, tag, 5);
console.log(tagged[tag], symbolCount(tagged));
