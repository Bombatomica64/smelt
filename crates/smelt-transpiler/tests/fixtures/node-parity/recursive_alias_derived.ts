// Types TypeScript derives from a recursive alias name the object types it declares.
type E = { k: "n"; v: number } | { k: "g"; o: E; note?: string };
type Group = Extract<E, { k: "g" }>;
type Leaf = Exclude<E, { k: "g" }>;
type Inner = Group["o"];

function group(o: E): Extract<E, { k: "g" }> {
  return { k: "g", o };
}
function total(e: E): number {
  return e.k === "n" ? e.v : total(e.o);
}

const leaf: Leaf = { k: "n", v: 4 };
const made: Group = group(leaf);
const inner: Inner = made.o;
const whole: E = made;
made.note = "x";
console.log(total(whole), made.note, whole === made, inner === leaf, JSON.stringify(whole));
const part: Partial<E> = { k: "n" };
console.log(JSON.stringify(part));
console.log(total({ k: "g", o: { k: "n", v: 6 } }));
const held = { k: "g" as const, o: { k: "n" as const, v: 8 } };
console.log(total(held));
const erased = whole as unknown as E;
console.log(erased.k, total(erased));
