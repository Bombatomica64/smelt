import type { int32 } from "bun";

class Ruler {
  at: int32 = 0;
  move(by: number, to: int32): number { this.at = to; return by; }
}

// How a method is reached does not change what its argument is stored into.
class Stepper extends Ruler {
  more = 0.5;
  move(by: number, to: int32): number { return super.move(by, to) * 2; }
}
interface Movable { move(by: number, to: int32): number; }
abstract class Shape {
  abstract grow(by: int32): number;
  twice(by: int32): number { return this.grow(by) + this.grow(by); }
}
class Square extends Shape {
  side: int32 = 0;
  grow(by: int32): number { this.side = (this.side + by) | 0; return this.side / 2; }
}
function reached(): string {
  const r: Ruler = new Stepper();
  const m: Movable = new Ruler();
  const o: Ruler | undefined = new Ruler();
  return [r.move(1.5, 3), r.at / 2, m.move(0.5, 4), o?.move(2.5, 5), new Square().twice(3)].join();
}

console.log(reached());
