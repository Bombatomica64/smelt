class C {
  z: number;
  constructor(a?: number, b?: number) {
    this.z = arguments.length;
  }
}
console.log(new C().z, new C(undefined).z, new C(1, undefined).z);
class D extends C {
  constructor(a?: number) {
    super(a);
  }
}
class E extends C {}
console.log(new D().z, new E().z, new E(1).z);
export {};
