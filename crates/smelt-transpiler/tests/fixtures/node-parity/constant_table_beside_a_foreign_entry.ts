// Two tables nothing writes to, beside a dictionary and a `Map` of their types that hold
// an entry of another one.
const NAMES: Record<string, string> = { a: "ay", b: "be" };
const SIZES = new Map<string, number>([["a", 1], ["b", 2]]);

function nameOf(key: string): string {
  return NAMES[key] || key;
}
function sizeOf(key: string): number {
  return (SIZES.get(key) ?? 0) + 1;
}
function kindOf(key: string): string {
  return `${typeof NAMES[key]} ${typeof SIZES.get(key)}`;
}

const held: Record<string, string> = { a: "one" };
const wide: Record<string, unknown> = held;
wide.b = 7;
const counted = new Map<string, number>([["a", 1]]);
const open: Map<string, unknown> = counted;
open.set("b", "two");
console.log(nameOf("a"), nameOf("z"), sizeOf("b"), sizeOf("z"), kindOf("a"), kindOf("z"));
console.log(held.a, held.b, typeof held.b, counted.get("a"), counted.get("b"));
