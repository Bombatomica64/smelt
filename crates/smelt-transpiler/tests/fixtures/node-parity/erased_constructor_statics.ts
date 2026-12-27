// The statics of a class read and written through `instance.constructor`.
class A {
  static made = 0;
  static make(): A {
    A.made++;
    return new A();
  }
  static tag = "A";
  name1(): string {
    return (this.constructor as typeof A).tag;
  }
}
class B extends A {
  static tag = "B";
}
const a: any = new A();
const b: any = new B();
console.log(a.constructor.tag, b.constructor.tag, a.constructor.made);
A.make();
console.log(a.constructor.made, b.constructor.made);
a.constructor.made = 10;
console.log(A.made);
console.log(a.constructor === A, b.constructor === B, a.constructor.name, b.constructor.name);
const n = a.constructor.make();
console.log(n instanceof A, A.made);
console.log(new a.constructor() instanceof A);
