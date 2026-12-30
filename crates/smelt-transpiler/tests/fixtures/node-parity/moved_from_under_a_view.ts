type Tree = { value: number; name: string; children: Tree[] };
type Order = { id: string; tree: Tree; note: string };
function make(n: number): Order {
  return { id: "o" + n, note: "n" + n, tree: { value: n, name: "t" + n, children: [{ value: n + 1, name: "c" + n, children: [] }, { value: n + 2, name: "d" + n, children: [] }] } };
}
function read(n: number, on: boolean): string {
  const order = make(n); let out = "";
  const first = order.tree.children[0];
  out += first.name + first.value + first.name;
  if (on) out += order.note;
  const tree = order.tree; const kept = tree.children[1];
  out += tree.name + kept.name + kept.value + kept.name + tree.children.length;
  return out + order.id;
}
function kept(n: number, into: Tree[]): string {
  const order = make(n);
  const first = order.tree.children[0];
  const name = first.name + first.value;
  into.push(order.tree);
  return name + order.note + into.length;
}
function beside(n: number, into: string[]): string {
  const order = make(n);
  const first = order.tree.children[0];
  into.push(order.note);
  return first.name + first.value + first.name + into.length;
}
function looped(n: number): string {
  let out = ""; const into: Tree[] = [];
  for (let i = 0; i < n; i++) {
    const order = make(i); const first = order.tree.children[i % 2];
    if (i > 1) { out += first.name + first.value; }
    const tree = order.tree; out += tree.name; into.push(tree);
  }
  return out + into.map((t) => t.name + t.children.length).join();
}
const all: Tree[] = []; const texts: string[] = [];
console.log(read(1, true), read(2, false), kept(3, all), all[0].children[1].name, beside(4, texts), texts.join(), looped(4));
function sizes(n: number, into: Tree[]): number {
  const order = make(n);
  let sum = order.tree.children[0].value + order.tree.children[1].name.length;
  if (n > 5) { sum += order.tree.children[0].children.length; }
  sum += count(order.tree.children[1].children) + order.tree.children.length;
  into.push(order.tree);
  return sum + order.id.length;
}
function count(xs: Tree[]): number { return xs.length + xs.length; }
function check(a: unknown, b: unknown): void { console.log(a === b); }
function decoded(n: number): void {
  const order = make(n);
  check(order.tree.children[0].value, n + 1);
  check(order.tree.children[0].children.length, 0);
  const tail = order.tree.children[0].children.length + order.note;
  check(tail, "0n" + n);
}
console.log(sizes(1, all), sizes(9, all), all.length); decoded(5);
