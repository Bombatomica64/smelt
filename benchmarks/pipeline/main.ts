interface Row { id: number; group: string; value: number; flag: boolean }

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

export function selectRows(rows: Row[]): Row[] {
  return byGroup(rows, row => row.group);
}
