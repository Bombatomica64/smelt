interface Left { a: number }
interface Right { b: number }
type Both = Left & Right;
function meet(o: Both): void { const l: Left = o; const r: Right = o; r.b = 5; l.a = 7; console.log(o.a, o.b); }
meet({ a: 1, b: 2 });
function bump(r: Right): void { r.b += 10; }
function inline(o: { a: number } & { b: number }): void {
  const add = () => { const l: Left = o; l.a += 1; };
  add(); bump(o); bump(o);
  console.log(o.a, o.b, JSON.stringify(o));
}
const shared: Both = { a: 1, b: 2 };
inline(shared); meet(shared);
console.log(shared.a, shared.b);
const list: Both[] = [shared, { b: 4, a: 3 }];
const rights: Right[] = [];
for (const item of list) { const r: Right = item; rights.push(r); }
for (const r of rights) r.b *= 2;
console.log(list.map((x) => `${x.a}:${x.b}`).join(","));
const copy = { ...shared, a: 100 };
copy.b = -1;
console.log(copy.a, copy.b, shared.a, shared.b, Object.keys(copy).join());
const spread: Both = { ...{ a: 5 }, ...{ b: 6 } };
console.log(spread, Object.keys(spread), Object.entries(spread));
const parsed: Both = JSON.parse('{"a":1,"b":9}');
const pr: Right = parsed; pr.b++;
console.log(parsed.b, JSON.stringify(parsed));
const m = new Map<string, Left & Right>([["x", shared]]);
const got = m.get("x"); if (got) { got.a = 42; }
console.log(shared.a);
function make(): Left & Right { return { a: 8, b: 9 }; }
const made: Both = make(); console.log(made.a + made.b);
let cur: (Left & Right) | null = null;
cur = made; cur.b = 77; console.log(made.b);
class Holder { both: Both; constructor(both: Both) { this.both = both; } poke(): void { const r: Right = this.both; r.b = 0; } }
const h = new Holder(made); h.poke(); console.log(made.b, h.both === made);
