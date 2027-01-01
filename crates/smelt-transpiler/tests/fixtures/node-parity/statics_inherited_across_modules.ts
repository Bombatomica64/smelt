import { Root, Shape } from "./base.ts";
function total() { return Shape.made + Shape.unit; }
function named(prefix: string) {
  class Named extends Shape { static unit = prefix.length; hello() { return prefix + this.side; } static get kind(): string { return "named " + super.kind; } }
  return Named;
}
const A = named("ab"), B = named("abc");
console.log(new A(4).hello(), new B(5).side, total(), Shape.made, Root.made, A.made);
console.log(A.describe(), B.describe(), Shape.describe(), Root.describe());
Shape.kind = "12345"; console.log(Shape.made, Root.made, A.kind, B.kind, Root.kind);
console.log(Shape.create(3).side, A.create(3).side, A.create(1) instanceof A, A.create(1) instanceof B, B.create(2).side);
for (const S of [Shape, A]) console.log(S.unit, S.kind, S.name);
const held: any = B; console.log(held.unit, held.kind, held.made, Object.keys(held));
held.made = 9; console.log(B.made, Shape.made, A.made);
