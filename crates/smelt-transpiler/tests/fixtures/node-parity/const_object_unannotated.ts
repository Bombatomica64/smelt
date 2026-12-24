// A constant without an annotation has the type TypeScript infers, so an object
// inside it is one object for every reader that names a type for it.
const conf = { a: { n: 1 }, tags: ["x"], width: 3 };
class Reader {
  get(): { n: number } { return conf.a; }
  width(): number { return conf.width; }
}
const reader = new Reader();
const viaClosure = (): string[] => conf.tags;
console.log(reader.get() === conf.a, viaClosure() === conf.tags, reader.width());
reader.get().n = 5;
viaClosure().push("y");
console.log(conf.a.n, conf.tags.length);

const named = { width: 3, name: "c", inner: { n: 1 } };
function inner(): { n: number } { return named.inner; }
inner().n = 4;
console.log(named.inner.n, inner() === named.inner, named.width, named.name);

const passed = { width: 3, inner: { n: 1 } };
function grow(target: { width: number }): void { target.width = 8; }
function widths(): number[] { return [passed.width, passed.inner.n]; }
grow(passed);
console.log(widths().join());

const written = { leaf: { n: 1 }, rows: [{ n: 2 }], width: 3 };
function write(): void {
  written.leaf.n = 10;
  written.rows[0]!.n++;
  written.rows.push({ n: 4 });
}
function leaf(): { n: number } { return written.leaf; }
const held = written.leaf;
write();
console.log(leaf().n, held.n, written.rows.map((row) => row.n).join(), leaf() === held);
