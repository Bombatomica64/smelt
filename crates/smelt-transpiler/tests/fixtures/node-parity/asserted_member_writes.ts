function mark(o: unknown): void { (o as { seen: boolean }).seen = true; }
const target: { seen: boolean; n: number } = { seen: false, n: 1 };
mark(target);
console.log(target);
const bag: Record<string, unknown> = { a: 1 };
const view = bag as { a: number };
view.a = 5;
console.log(bag, view === (bag as unknown));
function dig(o: unknown): number { const v = o as { p: { q: number } }; return v.p.q; }
console.log(dig({ p: { q: 3 } }));
interface Counter { n: number; label?: string; list: number[] }
class Real { n = 1; label = "real"; list = [1]; }
function bump(o: unknown): void {
  (o as Counter).n = 5;
  (o as Counter).n += 2;
  (o as Counter).n++;
  (o as { label?: string }).label = "set";
  (o as { label?: string }).label ??= "never";
  (o as { list: number[] }).list = [7, 8];
}
const plain: { n: number; label?: string; list: number[] } = { n: 0, list: [] };
bump(plain);
console.log(plain);
const real = new Real();
bump(real);
console.log(real.n, real.label, real.list);
const open: Record<string, unknown> = {};
bump(open);
console.log(open);
function assign(o: unknown): void { const v = o as Counter; v.n = 100; console.log(v.n + 1); }
assign(plain); assign(real);
console.log(plain.n, real.n);
interface Leaf { value: number; note?: string } interface Tree { left: Leaf; right?: Leaf; kids: Leaf[]; size(): number }
function deep(o: unknown): void {
  const t = o as Tree;
  console.log(t.left.value + 1, t.left.note, t.kids[0]!.value, t.kids.length, t.right?.value);
  t.left.value = 10;
  (o as Tree).left.note = "n";
  (o as { left: { value: number } }).left.value += 1;
  t.kids[0]!.value = 77;
  console.log(t.size());
}
const source: Record<string, unknown> = { left: { value: 1 }, kids: [{ value: 3 }], size: () => 4 };
deep(source);
console.log(JSON.stringify(source));
class T { left: Leaf = { value: 1 }; kids: Leaf[] = [{ value: 3 }]; size() { return this.kids.length; } }
const inst = new T();
deep(inst);
console.log(inst.left, inst.kids[0]);
function absentLeft(o: unknown): void {
  try { console.log((o as Tree).left.value); } catch (e) { console.log(e instanceof TypeError); }
}
absentLeft({}); absentLeft({ left: { value: 2 } });
