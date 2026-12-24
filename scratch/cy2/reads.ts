class Q { n = 1; constructor(public h: H) { h.look(); } hi(): string { return "hi"; } }
class H {
  s = "a"; q: Q;
  constructor() { this.look(); this.q = new Q(this); this.look(); }
  look(): void {
    console.log(this.q === undefined, this.q == null, !this.q, typeof this.q);
    const q = this.q;
    console.log(q === undefined);
    pass(this.q);
    wide(this.q);
    const kept: Q[] = [this.q];
    console.log(kept.length, kept[0] === this.q);
    try { console.log(this.q.n, this.q.hi()); } catch (e) { console.log(e instanceof TypeError); }
  }
}
function pass(q: Q): void { console.log(q === undefined ? "none" : "some"); }
function wide(q: Q | undefined): void { console.log(q ? "some" : "none"); }
new H();
