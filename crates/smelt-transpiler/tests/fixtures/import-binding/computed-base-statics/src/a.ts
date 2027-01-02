import { show } from "./b.ts";
import { of } from "./c.ts";

class Box {
  name = "module";
}
function sized(n: number) {
  class Box {
    static size = n;
    static grow(by: number): number {
      return n + by;
    }
    height = n;
  }
  return Box;
}
const arrow = (n: number) => class { static size = n; height = n; };
export const written = function (n: number) {
  return class { static size = n; height = n; };
};
const made = arrow(5);
const all = { mk(n: number) { return class { static size = n; height = n; }; } };

export class Tree extends sized(3) {
  leaves = 1;
}
export class Oak extends Tree {
  acorns = 2;
}
export class Bush extends arrow(4) {
  twigs = 3;
}
export class Moss extends made {}
export class Fern extends written(6) {}
export class Reed extends of(7) {}
export class Yew extends all.mk(8) {}
export function run(): void {
  console.log(show(), new Box().name);
}
