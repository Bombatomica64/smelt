// Inner lists that already hold erased elements, handed on inside another list.
function firstPush(rows: unknown[], value: unknown): void {
  (rows[0] as unknown[]).push(value);
}
function main(): void {
  const inner: unknown[] = [1];
  const rows: unknown[][] = [inner, []];
  firstPush(rows, "x");
  inner.push(2);
  console.log(inner.join(), rows[0].length, rows[0] === inner);
  const erased = rows as unknown[];
  (erased[1] as unknown[]).push("late");
  erased.push([3, 4]);
  rows[2].push(5);
  console.log(rows.length, rows[1].join(), (erased[2] as unknown[]).join());
  const pairs: [string, unknown[]][] = [["k", inner]];
  const wrapped = pairs as unknown[];
  ((wrapped[0] as unknown[])[1] as unknown[]).push("deep");
  console.log(inner.join(), pairs[0][1].length);
}
main();
