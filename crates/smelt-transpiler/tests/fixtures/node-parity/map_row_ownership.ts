interface Entry { id: number; tag: string }

function remember<T>(rows: T[], read: (row: T, pos: number, all: T[]) => number): T[] {
  const values = new Map<number, T>();
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    const key = read(row, i, rows);
    values.set(key, row);
  }
  return Array.from(values.values());
}

const rows: Entry[] = [{ id: 1, tag: "a" }, { id: 2, tag: "b" }];
const selected = remember(rows, (row, i, all) => {
  all[i] = { id: 10 + i, tag: "new" };
  return row.id;
});
console.log(selected[0].id, selected[1].id, rows[0].id, rows[1].id);

function snapshot(values: Map<number, Entry>): Entry[] {
  return Array.from(values.values());
}
const vals = new Map<number, Entry>();
const alias = vals.set(1, selected[0]);
alias.set(2, selected[1]);
const old = snapshot(vals);
alias.set(1, rows[0]);
console.log(old.length, old[0].tag, old[1].tag, vals.size, snapshot(vals)[0].id);
console.log(snapshot(new Map<number, Entry>()).length);
