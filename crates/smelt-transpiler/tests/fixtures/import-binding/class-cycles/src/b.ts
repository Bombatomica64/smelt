import { Tree, Oak, grow } from "./a.ts";
import * as a from "./a.ts";

export class Leaf {
  constructor(public tree: Tree) {}
}
export function build(k: typeof Tree): Tree {
  return new k();
}
export function describe(): string {
  Tree.count = 10;
  const t = Tree.make();
  const C = Tree;
  const c = new C();
  const oak = Oak.make();
  return [
    Tree.count,
    Tree.doubled,
    Tree.label,
    Oak.kind,
    Oak.label,
    Oak.count,
    c.v,
    build(Tree).v,
    build(Oak) instanceof Oak,
    t instanceof Tree,
    oak instanceof Oak,
    a.Tree.count,
    a.Oak.label,
    grow(t).tree === t,
  ].join(" ");
}
