// Where a function goes says the type of what it returns.
interface Box {
  value: string;
}
interface Page {
  x: () => Box;
}
function make(v: string): Page {
  const b = { value: v };
  const f = () => b;
  return { x: f };
}
const p = make("a");
p.x().value = "n";
console.log(p.x().value, p.x() === p.x());
interface Deep {
  x: () => () => Box;
}
function deep(v: string): Deep {
  return {
    x: (() => {
      const b = { value: v };
      const f = () => b;
      return () => f;
    })(),
  };
}
const d = deep("a");
d.x()().value = "n";
console.log(d.x()().value);
interface Row {
  id: number;
  name: string;
}
class Table {
  rows: Row[] = [];
  fill(make: (i: number) => Row): void {
    for (let i = 0; i < 2; i++) {
      const r = make(i);
      this.rows.push(r);
      r.name += "!";
    }
  }
}
const t = new Table();
const made: Row[] = [];
t.fill((i) => {
  const r = { id: i, name: "n" + i };
  made.push(r);
  return r;
});
console.log(t.rows, made[0] === t.rows[0]);
t.fill((i) => ({ id: i, name: "m" }));
console.log(t.rows.length);
const mk = (i: number) => ({ id: i, name: "k" });
const typed: (i: number) => Row = mk;
const r = typed(3);
t.rows.push(r);
r.name = "z";
console.log(t.rows[4]!.name, t.rows[4] === r);
const rows: Row[] = [1, 2].map((i) => ({ name: "first", id: i }));
console.log(rows, rows.map((mk2) => mk2.id).join());
export {};
