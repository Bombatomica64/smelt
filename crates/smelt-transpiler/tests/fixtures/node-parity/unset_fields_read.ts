// What a reader does with the unset field.
class Q { n = 1; constructor(public h: H) {} }
class H { q!: Q; z: Q | undefined;
  tests(): string { return [this.q ? "y" : "n", typeof this.q === "object" ? "y" : "n", typeof this.q, !!this.q, Boolean(this.q), this.q instanceof Q, `${this.q === undefined}`].join(); }
  kinds(): string { return [typeof this.q === "object", typeof this.q !== "object", typeof this.q === "undefined", typeof this.q === "function"].join(); }
  or(): Q { return this.q || new Q(this); }
  nullish(): Q { return this.q ?? new Q(this); }
  chain(): number | undefined { return this.q?.n; }
  local(): string { const q = this.q; const again = q; if (!q) return "no " + (again === undefined); return "n" + q.n; }
  pull(): number { const { q } = this; if (!q) return 0; return q.n; }
  opt(): boolean { this.z = this.q; return this.z === undefined; }
  wide(): string { const u: unknown = this.q; return typeof u; }
  later(): string { const q = this.q; const f = () => (q === undefined ? "gone" : "here"); return f(); }
  fill(): Q { this.q ??= new Q(this); return this.q; }
  set(): void { this.q.n = 4; }
}
function takes(q?: Q): string { return q === undefined ? "none" : "some"; }
const h = new H();
const show = () => console.log(h.tests(), h.kinds(), h.or().n, h.nullish().n, h.chain(), h.local(), h.pull(), h.opt(), h.wide(), h.later(), takes(h.q));
show(); console.log(h.q, String(h.q));
class Up { constructor(public d: Down) {} } class Down { u: Up; constructor() { this.look(); this.u = new Up(this); this.look(); }
  look(): void { const u = this.u; console.log(u === undefined, this.u == null, typeof u); pass(u ? "set" : "unset"); if (this.u) console.log(this.u.d === this); } }
function pass(s: string): void { console.log(s); }
new Down();
try { h.set(); } catch (e) { console.log(e instanceof TypeError, String(e)); }
let ran = 0; const bump = () => ++ran;
class V { add(n: number): number { return n; } constructor(public w: W) {} } class W { v!: V; }
const w = new W(); try { w.v.add(bump()); } catch (e) { console.log(String(e), ran); }
h.fill(); h.set(); show(); console.log(h.q.n, h.q === h.z);
