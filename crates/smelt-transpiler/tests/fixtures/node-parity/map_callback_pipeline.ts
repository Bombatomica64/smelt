interface Row { id: number; group: string }

function firstBy<T, K>(rows: readonly T[], keyOf: (row: T, pos: number, all: readonly T[]) => K): T[] {
  const seen = new Map<K, T>();
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    const key = keyOf(row, i, rows);
    if (!seen.has(key)) seen.set(key, row);
  }
  return Array.from(seen.values());
}

function byGroup<T, G>(rows: T[], read: (row: T) => G): T[] {
  return firstBy(rows, read);
}

const rows: Row[] = [{ id: 1, group: "b" }, { id: 2, group: "a" }, { id: 3, group: "b" }];
const groups = byGroup(rows, row => row.group);
console.log(groups.length, groups[0].id, groups[1].id);
const numbers = firstBy(rows, (row, i, all) => {
  console.log(row.id, i, all.length);
  return i === 1 ? 0 : NaN;
});
console.log(numbers.length, numbers[0].id, numbers[1].id);
