// Each function looks at a value once and never again, and its callers go on
// using what they gave it.
type Shape = { kind: "dot"; x: number } | { kind: "text"; words: string };

function shout(text: string): string { return text.toUpperCase(); }
function hush(text: string): string { return text.toLowerCase(); }
function trimmed(text: string): string { return text.trim(); }
function headTrimmed(text: string): string { return text.trimStart(); }
function tailTrimmed(text: string): string { return text.trimEnd(); }
function starts(text: string, prefix: string): boolean { return text.startsWith(prefix); }
function ends(text: string, suffix: string): boolean { return text.endsWith(suffix); }
function pieces(text: string): string[] { return text.split(":"); }
function piecesBy(text: string, by: string): string[] { return text.split(by); }
function characters(text: string): string[] { return [...text]; }
function wellFormed(text: string): boolean { return text.isWellFormed(); }
function middle(text: string): string { return text.substring(1, 3); }
function digitAt(text: string): number { return text.search(/\d/); }
function priced(value: number, currency: string): string { return value + currency; }
function before(a: string, b: string): boolean { return a < b; }
function order(a: string, b: string): number { return a < b ? -1 : a > b ? 1 : 0; }
function encoded(text: string): string { return encodeURIComponent(text); }
function decoded(text: string): string { return decodeURIComponent(text); }
function dashed(text: string): string { return text.replace("a", (found) => `<${found}>`); }

function joined(items: unknown[], glue: string): string { return items.join(glue); }
function total(items: number[]): number {
  return items.reduce((sum, item, index, all) => sum + item * all.length + index, 0);
}
function distinct(items: string[]): number { return new Set(items).size; }
function flattened(items: unknown[]): number { return items.flat(2).length; }
function members(items: Set<string>): string[] { return [...items]; }
function names(record: Record<string, unknown>): string[] { return Object.keys(record); }
function entries(record: Record<string, unknown>): number { return Object.entries(record).length; }

function isDate(value: unknown): boolean { return value instanceof Date; }
function isMap(value: unknown): boolean { return value instanceof Map; }
function isError(value: unknown): boolean { return value instanceof Error; }
function isPromise(value: unknown): boolean { return value instanceof Promise; }
function isPattern(value: unknown): boolean { return value instanceof RegExp; }
function truthy(value: unknown): boolean { return !!value; }
function given(value?: unknown): boolean { return value ? true : false; }
function isNaNValue(value: unknown): boolean { return Number.isNaN(value); }
function isMissing(value: unknown): boolean { return value === undefined; }
function isDot(shape: Shape): boolean { return shape.kind === "dot"; }
function isText(value: string | number[]): boolean { return typeof value === "string"; }
function same(a: { id: number } | undefined, b: { id: number } | undefined): boolean { return a === b; }

const text = "  Banana 7:Cherry  ";
const others = ["pear", "apple", "pear"];
for (let turn = 0; turn < 2; turn++) {
  console.log([shout(text), hush(text), trimmed(text), headTrimmed(text), tailTrimmed(text)]);
  console.log(starts(text, "  B"), ends(text, "x"), pieces(text), piecesBy(text, "an"));
  console.log(characters("a😀b"), wellFormed(text), wellFormed("\ud800"), middle(text), digitAt(text));
  console.log(priced(3, "€"), before("a", "b"), before("b", "a"), [...others].sort(order));
  console.log(encoded(text), decoded("a%20b"), dashed(text));
}
const mixed: unknown[] = [1, "a", null, undefined, [2, [3]]];
const numbers = [1, 2, 3];
const letters = new Set(["x", "y"]);
const record: Record<string, unknown> = { b: 1, a: mixed, 2: null };
for (let turn = 0; turn < 2; turn++) {
  console.log(joined(mixed, "-"), total(numbers), distinct(others), flattened(mixed));
  console.log(members(letters), names(record), entries(record));
}
letters.add("z");
others.push("fig");
console.log(members(letters), distinct(others), mixed.length, numbers);

const values: unknown[] = [new Date(0), new Map(), new Error("e"), Promise.resolve(1), /a/, "", "s", 0, 5, NaN, null, undefined, {}, [], true, false, 0n, 2n];
for (const value of values) {
  console.log(
    isDate(value), isMap(value), isError(value), isPromise(value), isPattern(value),
    truthy(value), given(value), isNaNValue(value), isMissing(value), truthy(value),
  );
}
console.log(given());
const shapes: Shape[] = [{ kind: "dot", x: 1 }, { kind: "text", words: "w" }];
for (const shape of shapes) console.log(isDot(shape), isDot(shape), shape);
const either: (string | number[])[] = ["s", [1]];
for (const one of either) console.log(isText(one), one);
const thing = { id: 1 };
console.log(same(thing, thing), same(thing, { id: 1 }), same(undefined, undefined), same(thing, undefined), thing);
