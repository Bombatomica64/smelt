class Base<T> { run: (x: T) => string = () => "base"; maybe?: (x: T, n: number) => T; }
class Sub extends Base<number> { n: number = 1; }
const s = new Sub();
s.run = (x: number): string => `sub${x}`;
s.maybe = (x: number, n: number): number => x * n;
const u: any = s;
console.log(u.run(2), u.n, u.maybe(3, 4));
const g: any = s.run;
console.log(g(3));
const h: (x: number) => string = s.run;
console.log(h(4));
u.run = (x: any) => "w" + x;
console.log(s.run(5));
class Keep<T> {
  hit: (x: T) => string;
  constructor(hit: (x: T) => string) { this.hit = hit; }
  wrapped(): (x: T) => string { const f = this.hit; return f; }
  erased(): any { return this.hit; }
  set(next: (x: T) => string): void { this.hit = next; }
}
class Num extends Keep<number> { n = 2; }
const k = new Num((x) => `k${x}`);
console.log(k.wrapped()(1), k.erased()(2), k.hit(3));
k.set((x) => `s${x}`);
console.log(k.wrapped()(1), k.erased()(2), k.hit(3), (k as any).hit(4));
export {};
