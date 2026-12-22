class Counter {
  static start = 10;
  static step = 2;
  value = Counter.start;
  next = Counter.start + Counter.step;
  label = `#${Counter.start}`;
}
const c = new Counter();
Counter.start = 20;
const d = new Counter();
console.log(c.value, c.next, d.value, d.next, c.label, d.label);

function make(base: number): number {
  class Local {
    static base = base;
    doubled = Local.base * 2;
  }
  return new Local().doubled;
}
console.log(make(3), make(5));

const Named = class Shape {
  static sides = 4;
  corners = Shape.sides;
};
console.log(new Named().corners);

class Base { static unit = "m"; }
class Child extends Base {
  static scale = 3;
  text = Child.scale + Base.unit;
}
console.log(new Child().text);

// Near miss: an annotated field already lowered.
class Plain {
  static seed = 7;
  seeded: number = Plain.seed;
}
console.log(new Plain().seeded);
