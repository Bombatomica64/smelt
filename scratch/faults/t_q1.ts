function f(n: number): string {
  class A { static size = n; static up(): number { this.size += 1; return this.size; } }
  class C extends A { static note(): string { return `${A.size} ${C.size} ${A.up()}`; } m(): number { return A.size; } }
  class B { m(): number { return A.size + A.up(); } static s(): number { return A.up(); } }
  A.up();
  return `${new B().m()} ${B.s()} ${A.size} ${C.note()} ${new C().m()} ${A.size}`;
}
console.log(f(1), f(10));
