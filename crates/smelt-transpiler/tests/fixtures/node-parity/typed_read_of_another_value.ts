// A property read at its own type while the object holds a value of another one.
interface Num { v: number }
interface Wide { v: number | string }
function rename(o: Wide): void { o.v = "s"; }
class Pt { v: number; constructor(v: number) { this.v = v; } twice(): number { return this.v * 2; } }

const n: Num = { v: 1 };
rename(n);
const wide: Wide = n;
console.log(wide.v);
try { console.log(n.v + 1); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
n.v = 2;
console.log(n.v + 1, wide.v);

const pt = new Pt(1);
rename(pt);
try { console.log(pt.twice()); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
pt.v = 2;
console.log(pt.twice());
