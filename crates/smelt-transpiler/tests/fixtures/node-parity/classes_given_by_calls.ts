// The argument that says the class runs, at its place among the others.
type Constructor = new (...args: any[]) => object;
class Point { constructor(public x: number, public y: number) {} sum() { return this.x + this.y; } }
let picks = 0;
function pick(): typeof Point { picks += 1; console.log("picked", picks); return Point; }
function note(text: string): string { console.log("noted", text); return text; }
function Tagged<T extends Constructor>(Base: T, tag: string) { return class extends Base { tag = tag; }; }
const A = Tagged(pick(), note("a"));
const B = Tagged(pick(), note("b"));
const C = Tagged(Point, note("c"));
console.log(new A(1, 2).sum(), new B(3, 4).tag, new C(5, 6).tag, picks);
console.log(new A(1, 2) instanceof Point, new A(1, 2) instanceof B);
function Last<T extends Constructor>(tag: string, Base: T) { return class extends Base { last = tag; }; }
const D = Last(note("first"), pick() ?? Point);
console.log(new D(1, 1).last, new D(2, 2).sum());
const tag = (name: string) => { console.log("tag", name); return <T extends Constructor>(Base: T) => class extends Base { name = name; }; };
const E = tag("outer")(pick());
console.log(new E(7, 1).name, new E(7, 1).sum());
function Both<T extends Constructor>(Base: T) { return Tagged(Base, note("in")); }
const F = Both(pick());
console.log(new F(1, 2).tag, picks);
function Named<T extends Constructor>(Base: T) { return class extends Base { static own = Base.name; Point = "field"; }; }
console.log(Named(pick()).own, new (Named(Point))(1, 2).Point);
function inside(n: number): string {
  class Local { constructor(public x: number) {} n = n; }
  const own = () => { console.log("own", n); return Local; };
  const G = Tagged(own(), note("g")); const H = Tagged(Local, "h");
  return `${new G(1).x} ${new G(1).n} ${new H(2).tag}`;
}
console.log(inside(1), inside(2));
