interface Gauge { n: number; reset?(): void; size?: number }
class Meter { n = 1; get size() { return this.n * 2; } reset() { this.n = 0; } }
function use(g: Gauge) { g.reset?.(); console.log(g.n, g.size); }
const m = new Meter();
use(m);
console.log(m.n);
export {};
