// Statics of a base class made again by each call, reached from a subclass.
function make1(tag: string) {
  class Base { static made = 0; static step(): string { Base.made += 1; return `${tag}${Base.made}`; } }
  class Sub extends Base { static again(): string { return super.step(); } }
  return { Base, Sub };
}
const a1 = make1("a1");
console.log(a1.Base.step(), a1.Sub.step(), a1.Sub.again(), a1.Base.made, a1.Sub.made);
function make2(tag: string) {
  let calls = 0;
  class Base {
    static made = 0;
    static step(): string { Base.made += 1; calls += 1; return `${tag}${Base.made}/${calls}`; }
    static named(prefix: string = tag): string { return `${prefix}!`; }
    static later(): string { return [1, 2].map((n) => `${tag}${n}`).join(); }
  }
  class Sub extends Base { static again(): string { return super.step() + this.step(); } }
  return { Base, Sub, total: () => calls };
}
const a2 = make2("a2"); const b2 = make2("b2");
console.log(a2.Base.step(), a2.Sub.step(), a2.Sub.again(), a2.Base.made, a2.Sub.made, a2.total());
console.log(b2.Sub.step(), b2.Sub.named(), b2.Sub.named("x"), b2.Sub.later(), b2.total());
export {};
