function f(n: number): string {
  class A { static size = n; v = 1; static up(): number { this.size += 1; return this.size; } }
  class C extends A { static note(): string { return `${A.size} ${C.size} ${A.up()}`; } m(): number { return A.size; } }
  class B {
    a = new A();
    m(): number { return A.size + A.up(); }
    static s(): number { return A.up(); }
    static set(k: number): void { A.size = k; }
    make(): boolean { const a = new A(); return a instanceof A && !(a instanceof C) && new C() instanceof A; }
    later = (): number => { A.size += 2; return [1, 2].map((x) => x + A.size)[0]!; };
  }
  class D { c = new C(); m(): string { return `${C.note()} ${this.c instanceof A} ${B.s()}`; } }
  A.up();
  const parts: unknown[] = [new B().m(), B.s(), A.size, C.note(), new C().m()];
  A.size = 50;
  parts.push(new B().m(), new B().make(), new A() instanceof A, new B().a instanceof A, new B().later());
  B.set(9);
  A.size += 1;
  parts.push(A.size, C.size, new D().m(), Object.keys(B).join(), Object.keys(A).join());
  return parts.join(" ");
}
console.log(f(1));
console.log(f(10));
function loop(): string {
  const made: string[] = [];
  for (let i = 0; i < 3; i++) {
    class P { static at = i; }
    class Q { read(): number { P.at += 10; return P.at; } }
    const q = new Q();
    q.read();
    made.push(`${q.read()} ${P.at}`);
  }
  return made.join();
}
console.log(loop());
