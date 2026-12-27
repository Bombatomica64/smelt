class C {
  q(a?: string): number {
    return arguments.length;
  }
  static s(a?: string): number {
    return arguments.length;
  }
}
console.log(new C().q(), new C().q(undefined), C.s(), C.s(undefined));
const i: any = new C();
console.log(i.q(), i.q(1, 2));
class D extends C {
  q(a?: string): number {
    return super.q(a) * 10;
  }
}
console.log(new D().q(), (new D() as C).q());
export {};
