import { Tree, Leaf } from "./a.ts";

function total(tree: Tree): number {
  return tree.sum() + tree.hi();
}
export function show(): string {
  const t = new Tree();
  t.y = 5;
  const l = new Leaf();
  return [t.x, t.y, t.sum(), total(t), t instanceof Tree, l.z, l.sum(), l instanceof Tree].join(" ");
}
