import { Leaf, describe } from "./b.ts";

export class Tree {
  static count = 0;
  static label = "tree";
  v = 1;
  static make(): Tree {
    Tree.count++;
    return new Tree();
  }
  static get doubled(): number {
    return Tree.count * 2;
  }
}
export class Oak extends Tree {
  static kind = "oak";
}
export function grow(tree: Tree): Leaf {
  return new Leaf(tree);
}
export function treeReport(): string {
  return describe();
}
