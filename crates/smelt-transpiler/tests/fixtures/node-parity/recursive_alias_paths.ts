// A property path narrowed to arms written in place: the read is that arm, and shares the object.
type E = { k: "n"; v: number } | { k: "g"; o: E } | { k: "p"; l: E; r: E };
type Tree<T> = { l: Tree<T>; r: Tree<T> } | { leaf: T };
type Slot = { kind: "text"; text: string } | { kind: "size"; size: number };
type Box = { slot: Slot; tree: Tree<number> };

const e: E = { k: "g", o: { k: "g", o: { k: "n", v: 3 } } };
if (e.k === "g" && e.o.k === "g") {
  const held = e.o;
  held.o = { k: "n", v: 10 };
  console.log(JSON.stringify(e), e.o === held);
}
function left(from: E): string {
  if (from.k !== "g" || from.o.k === "n") return "none";
  const two = from.o;
  return two.k === "g" ? `g ${two.o.k}` : `p ${two.l.k} ${two.r.k}`;
}
console.log(left(e), left({ k: "g", o: { k: "p", l: { k: "n", v: 1 }, r: e } }), left({ k: "n", v: 1 }));

const box: Box = { slot: { kind: "size", size: 2 }, tree: { l: { leaf: 1 }, r: { leaf: 2 } } };
if (box.slot.kind === "size") {
  const slot = box.slot;
  slot.size = 7;
}
if ("l" in box.tree) {
  const branch = box.tree;
  branch.l = { leaf: 5 };
}
console.log(JSON.stringify(box));
