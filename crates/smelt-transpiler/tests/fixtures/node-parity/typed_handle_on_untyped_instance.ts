// A class instance held by an untyped object, taken out at its own type.
class Cell {
  tags: string[] = [];
  n = 0;
  add(t: string) {
    this.tags.push(t);
    this.n++;
    return this;
  }
}
const q: any = { cells: [new Cell()], byName: { one: new Cell() } };
function hasCell(c: any): boolean {
  return (q.cells as Cell[]).includes(c as Cell);
}
console.log(hasCell(q.cells[0]), hasCell(new Cell()));
q.cells[0].tags.push('u');
const cell = q.cells[0] as Cell;
cell.add('v');
console.log(JSON.stringify(q), cell.tags.length);
function second(): Cell {
  return q.cells[0];
}
second().add('w').n += 10;
const { one } = q.byName as { one: Cell };
one.add('x');
q.byName.one.n++;
for (const each of q.cells as Cell[]) each.add('y');
console.log(JSON.stringify(q), cell.n, second() === cell, one.n, one === q.byName.one);
