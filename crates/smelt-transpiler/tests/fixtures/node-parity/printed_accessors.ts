// An object literal with accessors, printed as Node prints it.
export {};
const o = {
  v: 1,
  get x(): number {
    return this.v;
  },
  set x(n: number) {
    this.v = n;
  },
  get y(): number {
    return 1;
  },
  set z(n: number) {
    this.v = n;
  },
};
console.log(o);
console.log({ in: o });
