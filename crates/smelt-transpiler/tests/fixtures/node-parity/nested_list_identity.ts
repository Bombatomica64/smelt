function pushInner<T>(rows: T[]): void {
  void `${rows.length}${rows[0]}`;
  const loose: unknown[] = rows;
  (loose[0] as unknown[]).push(5);
}
const rows: number[][] = [[1], [2]];
const first = rows[0];
pushInner(rows);
console.log(rows[0].length, first.length, rows[0] === first);
function lastRow<T>(items: T[]): T { void `${items[0]}`; return items[items.length - 1]; }
const r = lastRow(rows);
r.push(9);
console.log(rows[1].join(","), r === rows[1]);
