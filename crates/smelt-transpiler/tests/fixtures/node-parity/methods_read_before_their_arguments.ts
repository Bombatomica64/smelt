// A method read ahead of its arguments is called on its object, in place.
class H {
  tag = "h";
  router: { tag: string; match: (a: string, b: string) => string };
  constructor() { this.router = { tag: "r", match: function (this: any, a: string, b: string) { return `${this.tag}:${a}:${b}`; } }; }
  next(): string { this.router.match = (a, b) => `replaced:${a}:${b}`; return "q"; }
  swap(): string { this.router = { tag: "s", match: () => "swapped" }; return "w"; }
  fail(): string { this.router.match = () => { throw new Error("late"); }; return "f"; }
  early(m: string): string { return this.router.match(m, this.next()); }
  moved(m: string): string { return this.router.match(m, this.swap()); }
  caught(m: string): string { try { return this.router.match(m, this.fail()) + this.router.match(m, "x"); } catch (e) { return (e as Error).message; } }
}
console.log(new H().early("a"), new H().moved("b"), new H().caught("c"));
let o: { n: number; f: (a: number, b: number) => string } = { n: 1, f: function (this: any, a, b) { return `${this.n} ${a} ${b}`; } };
const first = o;
const change = (): number => { o = { n: 2, f: () => "no" }; return 5; };
console.log(o.f(o.n, change()), first.n, o.n);
for (let i = 0; i < 2; i++) { const h = new H(); console.log(h.router.match(String(i), h.next()), h.early("z")); }
const kept = new H(); const passed = (f: (a: string, b: string) => string, b: string): string => f("p", b);
try { console.log(passed(kept.router.match, kept.next())); } catch (e) { console.log(e instanceof TypeError); }
export {};
