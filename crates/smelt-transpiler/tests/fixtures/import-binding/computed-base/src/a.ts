import { show } from "./b.ts";

function mk(n: number) {
  class Base {
    static size = n;
    x = 1;
    hi(): number {
      return this.x + 3;
    }
  }
  return Base;
}
export class Tree extends mk(3) {
  y = 2;
  sum(): number {
    return this.x + this.y;
  }
}
export class Leaf extends Tree {
  z = 9;
}
export function run(): void {
  console.log(show());
}
