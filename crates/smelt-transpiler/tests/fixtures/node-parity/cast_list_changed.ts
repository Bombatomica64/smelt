// A method that changes the list, called on a cast of it: the list under every name is one.
type Change = (list: unknown) => unknown;
const changes: [string, Change][] = [
  ["push", (list) => (list as number[]).push(9)],
  ["pop", (list) => (list as number[]).pop()],
  ["shift", (list) => (list as number[]).shift()],
  ["unshift", (list) => (list as number[]).unshift(8, 7)],
  ["splice", (list) => (list as number[]).splice(1, 1, 5, 6).length],
  ["sort", (list) => (list as number[]).sort((a, b) => a - b).length],
  ["reverse", (list) => (list as number[]).reverse().length],
  ["fill", (list) => (list as number[]).fill(0, 1).length],
];
for (const [name, change] of changes) {
  const list = [3, 1, 2];
  console.log(name, change(list), JSON.stringify(list));
}

function local(): string {
  const list: (number | null)[] = [3, null];
  const held: unknown = list;
  (held as unknown[]).push(null);
  (held as unknown[]).push(4);
  list.push(5);
  return `${JSON.stringify(list)} ${(held as unknown[]).length} ${held === list}`;
}

function field(row: { list: unknown }): number {
  (row.list as string[]).push("b");
  return (row.list as string[]).length;
}

function element(rows: unknown[]): number {
  let at = 0;
  (rows[at++] as string[]).push("x");
  return at;
}

const list = ["a"];
console.log(local(), field({ list }), element([list]), JSON.stringify(list));

for (const value of [null, undefined, 5, "text", {}] as unknown[]) {
  try {
    (value as number[]).push(1);
    console.log("pushed");
  } catch (error) {
    console.log(error instanceof TypeError, (error as Error).message);
  }
}
