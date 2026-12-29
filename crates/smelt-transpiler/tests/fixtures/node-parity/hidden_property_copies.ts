// Refused writes, copies without the hidden properties, and tables of descriptors.
const o: any = {};
Object.defineProperty(o, "g", { get: () => 1, enumerable: true });
try {
  o.g = 2;
} catch (e) {
  console.log((e as Error).message);
}
const k = "g";
try {
  o[k] = 2;
} catch (e) {
  console.log((e as Error).message);
}
class Box {
  v = 1;
}
const a: any = { v: 1 };
const b: any = { v: 1 };
Object.defineProperty(a, "meta", { value: 1 });
console.log(JSON.stringify({ a, b }), Object.keys(new Box()).join());
const typed: Record<string, number> = { one: 1, two: 2 };
Object.defineProperty(typed, "two", { enumerable: false });
const { one, ...rest } = typed;
console.log(one, rest, typed["two"]);
for (const key in typed) console.log(key);
delete typed["two"];
typed["two"] = 3;
console.log(typed);
const table: any = Object.defineProperties(
  {},
  { x: { value: 1, enumerable: true }, y: { value: 2 } },
);
console.log(
  table,
  table.y,
  Object.prototype.propertyIsEnumerable.call(table, "y"),
  Object.prototype.hasOwnProperty.call(table, "y"),
);
console.log(
  Reflect.getOwnPropertyDescriptor(table, "y"),
  Object.getOwnPropertyDescriptor(table, "x")?.enumerable,
);
const sym = Symbol("s");
const withSymbol: any = {};
Object.defineProperty(withSymbol, sym, { value: 1, enumerable: true });
console.log(withSymbol[sym], Object.getOwnPropertySymbols(withSymbol).length);
export {};
