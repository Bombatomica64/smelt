// Class instances held by literals without an annotation.
class Cell {
  n = 0;
  add(by: number): number {
    this.n += by;
    return this.n;
  }
}
class Counted extends Cell {
  calls = 0;
  add(by: number): number {
    this.calls += 1;
    return super.add(by);
  }
}
class Box<T> {
  held: T;
  constructor(held: T) {
    this.held = held;
  }
}
function hold(n: number): void {
  const holder = { inner: new Cell(), n };
  const cell = holder.inner;
  holder.inner.n = 5;
  console.log(cell.n, holder.inner.n, holder.n);
  cell.n += 1;
  console.log(holder.inner.add(2), cell === holder.inner);
  const old = holder.inner;
  holder.inner = new Cell();
  holder.inner.n = 1;
  console.log(old.n, cell.n, holder.inner.n, holder.inner === old);
}
hold(1);

function share(cell: Cell): string {
  const pair = { left: cell, right: cell, name: "pair" };
  pair.left.n = 9;
  return `${pair.right.n} ${pair.left === pair.right} ${pair.left === cell}`;
}
const given = new Counted();
console.log(share(given), given.n, given.add(1), given.calls);

function nested(): void {
  const box = new Box("b");
  const table = { rows: [{ cell: new Cell(), id: 1 }], box };
  for (const row of table.rows) row.cell.add(row.id);
  table.box.held = "changed";
  console.log(table.rows[0].cell.n, box.held, Object.keys(table).join());
}
nested();

function visit(cell: Cell, done: (part: { cell: Cell; id: number }) => void): void {
  done({ cell, id: 2 });
}
const seen = new Cell();
visit(seen, (part) => {
  part.cell.n = part.id;
});
console.log(seen.n);

// A subclass instance in a literal keeps its own fields at a slot of the base.
class Base {
  constructor(readonly n: number) {}
}
class Derived extends Base {
  constructor(n: number, readonly m: number) {
    super(n);
  }
}
function wrap(part: Derived): { part: Base } {
  return { part };
}
const wrapped = wrap(new Derived(1, 2)).part;
console.log(wrapped instanceof Derived ? wrapped.m : "lost", wrapped.n);
