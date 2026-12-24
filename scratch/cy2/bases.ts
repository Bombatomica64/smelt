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
