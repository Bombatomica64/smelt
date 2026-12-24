// A base constructor hands `this` to a list before the subclass stores anything.
const seen: Base[] = [];
class Base { k = 1; constructor() { seen.push(this); this.init(); } init(): void { console.log("base", this.k); } }
class Other { constructor(public s: Sub) {} say(): string { return "other"; } }
class Sub extends Base {
  o: Other;
  constructor(b: boolean) { super(); this.o = b ? new Other(this) : new Other(this); }
  init(): void { console.log("sub", this.o === undefined, this.o ? "set" : "unset"); }
}
const s = new Sub(true); s.init();
console.log(s.o.s === s, s.o.say(), seen.length, seen[0] === s, seen[0].k);
// The subclass closes the cycle.
class Low { tag = "low"; }
class High extends Low { up: Pair; constructor() { super(); this.up = new Pair(this); } }
class Pair { constructor(public low: High) {} }
const h = new High(); console.log(h.up.low === h, h.tag, h.up.low.up.low.tag);
// Generic.
class Gen<T> { constructor(public v: T, public owner: Own) {} }
class Own { g: Gen<number>; box: Gen<Own>;
  constructor() { this.g = new Gen(1, this); this.box = new Gen<Own>(this, this); }
}
const own = new Own();
console.log(own.g.v, own.box.v === own, own.g.owner.box.owner.g.v);
own.g.v = 5; console.log(own.box.v.g.v);
// A class that is its own field, and one whose initializer closes the cycle.
class Me { self: Me; n = 1; constructor() { this.self = this; } }
const m = new Me(); m.self.self.n = 2; console.log(m.self === m, m.n, m.self.self.self.n);
class Part { constructor(public b: Entire) {} }
class Entire { a: Part = new Part(this); tag = "b"; }
const b = new Entire(); console.log(b.a.b === b, b.a.b.a.b.tag);
b.a = new Part(b); b.a.b.tag = "c"; console.log(b.a.b === b, b.tag);
const two = [new Me(), new Me()]; console.log(two[0] === two[1], two[0].self === two[0], two.length);
// An interface whose field a getter answers with the object itself.
interface Ring { next: Ring; n: number }
class Link { constructor(public n: number) {} get next(): Ring { return this; } }
function walk(r: Ring): number { return r.next.next.n; }
const link = new Link(3); link.n = 4; console.log(walk(link), link.next.n);
