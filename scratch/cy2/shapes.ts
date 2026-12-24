// `this` handed out before, around and after the store.
class Seen { n = 1; constructor(public h: Holder) { h.look("in Seen"); } hi(): string { return "hi"; } }
class Holder {
  s = "a"; q: Seen;
  constructor() { this.look("before"); this.q = new Seen(this); this.look("after"); }
  look(at: string): void {
    console.log(at, this.q === undefined, this.q == null, !this.q, typeof this.q, this.q ? "yes" : "no");
    try { console.log(this.q.n, this.q.hi()); } catch (e) { console.log(e instanceof TypeError, String(e)); }
  }
}
new Holder();
// One branch only.
class Part { constructor(public w: Whole) {} name(): string { return "part"; } }
class Whole {
  p!: Part;
  constructor(set: boolean) { if (set) this.p = new Part(this); }
  text(): string { return this.p ? this.p.name() : "none"; }
}
console.log(new Whole(true).text(), new Whole(false).text());
const without = new Whole(false);
try { without.p.name(); } catch (e) { console.log(String(e)); }
without.p = new Part(without);
console.log(without.text(), without.p.w === without);
// A store inside `try`.
class Risk { constructor(public t: Try) { if (t.fail) throw new Error("no risk"); } }
class Try {
  r!: Risk;
  constructor(public fail: boolean) {
    try { this.r = new Risk(this); } catch (e) { console.log((e as Error).message); }
  }
}
console.log(new Try(false).r.t.fail, new Try(true).r === undefined);
// A closure made before the store.
class Made { constructor(public c: Closing, public tag: string) {} }
class Closing {
  m: Made; ask: () => string;
  constructor() {
    this.ask = () => this.m === undefined ? "unset" : this.m.tag;
    console.log(this.ask());
    this.m = new Made(this, "made");
    console.log(this.ask());
  }
}
console.log(new Closing().ask());
