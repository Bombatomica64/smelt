// A container of a type parameter: what only stores, moves or removes its
// items asks nothing of them.
function changesASet<T>(seen: Set<T>, first: T, second: T): boolean {
  seen.add(first);
  seen.add(second);
  const removed = seen.delete(second);
  return removed && seen.has(first) && !seen.has(second);
}

function emptiesASet<T>(seen: Set<T>): number {
  seen.clear();
  return seen.size;
}

function growsAList<T>(items: T[], extra: T[], one: T): void {
  items.push(one);
  items.push(...extra);
  items.unshift(one);
  items.splice(1, 1, one, ...extra);
}

function movesInAList<T>(items: T[]): void {
  items.reverse();
  items.copyWithin(0, 1);
  items.pop();
  items.shift();
}

function writesInAList<T>(items: T[], one: T): void {
  items[0] = one;
  items.fill(one, 1, 2);
}

function emptiesAList<T>(items: T[]): number {
  items.length = 0;
  return items.length;
}

function freezesAList<T>(items: T[]): boolean {
  Object.freeze(items);
  return Object.isFrozen(items);
}

function changesAMap<V>(held: Map<string, V>, value: V): boolean {
  held.set("a", value);
  held.set("b", value);
  return held.delete("b") && held.has("a");
}

function emptiesAMap<V>(held: Map<string, V>): number {
  held.clear();
  return held.size;
}

function changesARecord<V>(held: Record<string, V>, other: Record<string, V>, value: V): string[] {
  held["own"] = value;
  Object.assign(held, other);
  delete held["gone"];
  return Object.keys(held);
}

function sealsARecord<V>(held: { value: V }): boolean {
  Object.seal(held);
  return Object.isSealed(held);
}

function sortsBy<T>(items: T[], order: (left: T, right: T) => number): void {
  items.sort(order);
}

function foldsAList<T>(items: T[], size: (item: T) => number): number {
  return items.reduce((sum, item) => sum + size(item), 0);
}

async function awaitsAll<T>(items: Promise<T>[]): Promise<number> {
  const got = await Promise.all(items);
  return got.length;
}

// These ask what an item holds.
function joinsAList<T>(items: T[]): string {
  return items.join("/");
}

// These put a list of the parameter where any value goes.
function keepsRows<T>(kept: unknown[][], rows: T[][]): void {
  kept.push(...rows);
}

function keepsInFront<T>(kept: unknown[][], row: T[]): void {
  kept.unshift(row);
}

function keepsByDefault<T>(kept: Record<string, unknown[]>, row: T[]): void {
  kept["row"] ??= row;
}

async function main(): Promise<void> {
  const one = [1];
  const two = [2];
  const three = [3];

  const seen = new Set<number[]>();
  console.log(changesASet(seen, one, two), seen.size);
  for (const item of seen) item.push(10);
  console.log(one, emptiesASet(seen), seen.size);

  const items: number[][] = [];
  growsAList(items, [two, three], one);
  console.log(items);
  items[0].push(11);
  items[2].push(12);
  console.log(one, two, items[0] === one, items[2] === two);
  movesInAList(items);
  console.log(items);
  writesInAList(items, three);
  console.log(items, items[0] === three, items[1] === three);

  const frozen = [one];
  console.log(freezesAList(frozen), Object.isFrozen(frozen), Object.isFrozen(items));
  try {
    frozen.push(two);
  } catch (error) {
    console.log(error instanceof TypeError);
  }
  console.log(emptiesAList(items), items);

  const held = new Map<string, number[]>();
  console.log(changesAMap(held, two), held.get("a") === two, held.size);
  console.log(emptiesAMap(held), held.size);

  const record: Record<string, number[]> = { gone: one };
  console.log(changesARecord(record, { other: three }, two));
  console.log(record["own"] === two, record["other"] === three);
  console.log(sealsARecord({ value: one }));

  const byLength = [one, two, three];
  sortsBy(byLength, (left, right) => left.length - right.length);
  console.log(byLength, byLength[0] === three);
  console.log(foldsAList(byLength, (item) => item.length));
  console.log(await awaitsAll([Promise.resolve(one), Promise.resolve(two)]));

  console.log(joinsAList([1, 2]), joinsAList(["a", "b"]), joinsAList([true, null]));

  const rows = [["a"], ["b"]];
  const kept: unknown[][] = [];
  keepsRows(kept, rows);
  const front = ["c"];
  keepsInFront(kept, front);
  const defaults: Record<string, unknown[]> = {};
  keepsByDefault(defaults, front);
  rows[0].push("later");
  front.push("later");
  console.log(kept, defaults);
}

main();
