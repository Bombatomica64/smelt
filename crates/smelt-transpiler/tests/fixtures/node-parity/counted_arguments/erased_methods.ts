class M {
  p = 5;
  m(a: number = this.p, b?: string): string {
    return `${a} ${b}`;
  }
}
const i: any = new M();
console.log(i.m(), i.m(undefined), i.m(1, undefined), i.m(1, 2, 3), i.m.length);
export {};
