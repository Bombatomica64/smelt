import { even, twice, NAME, LIST, TABLE, Mode, isText, pick, Tree } from "./a.ts";
import * as a from "./a.ts";

export function odd(n: number): boolean {
  return n === 0 ? false : a.even(n - 1);
}
export function label(): string {
  return [NAME, LIST.length, TABLE.y, Mode.On, twice(4), pick("text"), pick(2) + 1, even(2)].join();
}
export function shout(v: unknown): string {
  return isText(v) ? v.toUpperCase() : "no";
}
export class Leaf {
  attach(tree: Tree): number {
    tree.add(this);
    return tree.size();
  }
  grow(): Tree {
    return new Tree();
  }
  isTree(v: unknown): boolean {
    return v instanceof Tree;
  }
}
