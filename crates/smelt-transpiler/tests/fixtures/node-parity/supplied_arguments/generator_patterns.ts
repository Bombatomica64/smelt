function* g({ a, b = 2 }: { a: number; b?: number }) { yield a; yield b; }
const o: { a: number; b?: number } = { a: 1 };
const it = g(o); o.a = 9; o.b = 7;
console.log([...it].join());
function* h([x]: number[], y: number) { yield x + y; }
const l = [1]; const ih = h(l, 1); l[0] = 50; console.log(ih.next().value);
class K { n = 3; *m(k = this.n) { yield k; yield this.n; } }
const k = new K(); const ik = k.m(); k.n = 8; console.log([...ik].join());
async function* ag(a: number, d = log("d")) { log("body"); yield a; yield d.length; }
function log(s: string): string { console.log(s); return s; }
async function run() {
  const x = ag(4); console.log("made");
  const [first, second, third] = [x.next(), x.next(), x.next()];
  const p = await first; const q = await second; const r = await third;
  console.log(p.value, q.value, r.done);
  const z = ag(1, "zz"); console.log((await z.return(undefined)).done, (await z.next()).done);
}
run();
export {};
