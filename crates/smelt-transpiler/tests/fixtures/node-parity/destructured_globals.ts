/** Members of a global that a pattern names: each is the member, wherever the pattern stands. */
const { parse, stringify: text } = JSON;
const { keys, freeze, isFrozen: frozen } = Object, { isArray, from } = Array;
console.log(parse("[1]"), text({ a: 1 }), keys(freeze({ a: 1 })), frozen(freeze({ b: 1 })), isArray([1]), from("ab"));
function inside(): unknown[] {
  const { max, PI, ["min"]: low } = Math, { isInteger, MAX_SAFE_INTEGER: most } = Number, { "now": now } = Date;
  let { fromCharCode } = String;
  return [max(1, 2), low(1, 2), PI > 3, isInteger(2), most, now() > 0, fromCharCode(65)];
}
console.log(inside());
// A name the module declares is no global.
function shadowed(): number { const Math = { max: (a: number, b: number): number => a - b, PI: 1 }; const { max, PI } = Math; return max(5, 2) + PI; }
console.log(shadowed(), Math.max(5, 2));
for (const { floor } = Math; ;) { console.log(floor(1.5)); break; }
const point = { x: 1, y: { z: 2 } }, { x, y: { z } } = point;
console.log(x, z);
export const { resolve } = Promise, { round } = Math;
console.log(round(1.6));
const { parseInt: whole, parseFloat: real } = Number, { prototype, entries } = Object, { fromCodePoint, name = "none" } = String;
console.log(whole("ff", 16), whole("12px"), whole("0x1f"), ["10", "11"].map((each) => whole(each, 2)), real("1.5x"), fromCodePoint(97, 128512), name);
console.log(prototype.hasOwnProperty.call(point, "x"), typeof prototype, entries(point).length);
// A default stands in for a member that is not there.
const mine = (a: number, b: number): number => a - b;
const { min = mine, E = 3 } = Math, { isSafeInteger = (n: unknown): boolean => false } = Number;
console.log(min(5, 2), E, isSafeInteger(4));
const { send = "no channel" } = process; console.log(send);
// An object the module declares is read once for each name, default or not.
let reads = 0; const local = { get size(): number { reads += 1; return 7; } }, { size = 0 } = local; console.log(size, reads);
const parsed = parseInt; console.log(parsed("ff", 16), parsed("7"));
export {};
