// A method with no stated result that returns `this` on some paths only.

class Gate {
  open = false; hits = 0;
  maybe(ok: boolean) { if (ok) { return this; } return null; }
  either(ok: boolean) { if (ok) { return this; } return "closed"; }
  perhaps(ok: boolean) { if (ok) { return this; } return undefined; }
  hit() { this.hits++; return this; }
}
class Door extends Gate { knob = "brass"; turn() { this.open = true; return this; } }
const d = new Door();
console.log(d.maybe(true) === d, d.maybe(false), d.perhaps(false), d.either(false));
console.log(d.maybe(true)?.turn().hit().knob, d.open, d.hits, d.perhaps(true)?.hit().hits);
const e = d.either(true);
if (typeof e !== "string") { e.hit().turn(); }
console.log(d.hits, e === d);
