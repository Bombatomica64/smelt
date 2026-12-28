// Classes made by a function, with and without statics, seen through `any` and extended by a module's class.
function make(n: number) {
  class Box { static size = n; constructor(public x: number) {} get() { return this.x; } }
  return Box;
}
const A = make(1), B = make(2);
const a = new A(3);
const erased: any = a, list: any = [new A(1), new B(2)], cls: any = A, both: any = [A, B];
console.log(erased instanceof A, erased instanceof B, list[0] instanceof A, list[0] instanceof B, list[1] instanceof B);
console.log(erased.constructor === A, a.constructor === A, a.constructor === B, list[1].constructor === B);
console.log(cls.name, both[0].name, both[1].size, both[0] === A, new both[1](7).get());
class Sub extends A { more() { return "m" + this.x; } }
const s = new Sub(9);
console.log(s.more(), s instanceof A, s instanceof B, s.constructor === Sub);
