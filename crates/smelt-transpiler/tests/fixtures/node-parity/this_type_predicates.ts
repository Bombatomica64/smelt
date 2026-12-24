// `this is Sub` and `asserts this is Sub` narrow the receiver, also in the copy a sibling class inherits.

abstract class Shape {
  name = "shape";
  isRound(): this is Round { return this instanceof Round; }
  assertRound(): asserts this is Round { if (!(this instanceof Round)) { throw new TypeError("not round"); } }
  rename(n: string): this { this.name = n; return this; }
  describe(): string { return this.isRound() ? `round ${this.grow().radius}` : `flat ${this.name}`; }
}
class Round extends Shape { radius = 1; grow(): this { this.radius++; return this; } }
class Ball extends Round { bounces = 0; bounce(): this { this.bounces++; return this; } }
class Flat extends Shape { sides = 4; }
const shapes: Shape[] = [new Flat().rename("tile"), new Ball().rename("ball").grow().bounce()];
for (const s of shapes) {
  if (s.isRound()) { console.log(s.grow().radius, s.name); } else { console.log("no", s.name); }
  console.log(s.describe());
}
const ball = new Ball();
if (ball.isRound()) { console.log(ball.bounce().bounces); }
function measure(s: Shape): number { s.assertRound(); return s.grow().radius; }
console.log(measure(ball), ball.radius);
try { measure(new Flat()); } catch (e) { console.log(e instanceof TypeError); }

class Fault extends Error {
  code = 0;
  constructor(message: string) { super(message); this.name = "Fault"; }
  withCode(code: number): this { this.code = code; return this; }
}
class Fatal extends Fault { why = ""; because(why: string): this { this.why = why; return this; } }
try { throw new Fatal("boom").withCode(3).because("x").withCode(4); }
catch (e) { if (e instanceof Fatal) { console.log(e.name, e.message, e.code, e.why, e instanceof Error); } }
