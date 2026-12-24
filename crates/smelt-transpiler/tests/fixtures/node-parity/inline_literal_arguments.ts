// Literals spelled where a type parameter takes them.
function sumBy<T>(items: readonly T[], value: (item: T) => number): number {
  let total = 0;
  for (const item of items) total += value(item);
  return total;
}
function maxBy<T>(items: readonly T[], value: (item: T) => number): T | undefined {
  let best: T | undefined;
  let top = -Infinity;
  for (const item of items) {
    const found = value(item);
    if (found > top) {
      top = found;
      best = item;
    }
  }
  return best;
}
function first<T extends readonly unknown[] | []>(items: T): T[number] {
  return items[0];
}
function literals(): number {
  const most = maxBy([{ a: 1, b: 5 }, { a: 2, b: 4 }], ({ a }) => a);
  const head = first([{ a: 1 }, { a: 3 }]);
  return sumBy([{ a: 1 }, { a: 2 }], (item) => item.a) + (most?.b ?? 0) + head.a;
}
console.log(literals());

const none: Array<{ a: number }> = [];
const some = [{ a: 1 }, { a: 2 }, { a: 3 }];
function mixed(held: { a: number }[]): number {
  return sumBy([...held, ...some], (item) => item.a);
}
console.log(mixed(none));
const copy = [...some];
copy[0].a = 10;
console.log(some[0].a, copy[0] === some[0], copy === some, copy.length);
function bump(items: { a: number }[]): void {
  for (const item of items) item.a += 1;
}
bump([...some, ...copy]);
console.log(some.map((item) => item.a).join(), JSON.stringify(copy));

function same<T>(left: T, right: T): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

function find<T>(items: readonly T[], test: (item: T) => boolean): T | undefined {
  for (const item of items) if (test(item)) return item;
  return undefined;
}
const points = [{ a: 1, b: 1 }, { a: 1, b: 2 }] as const;
function second(): number {
  const hit = find(points, ({ b }) => b === 2);
  return hit === points[1] ? hit.a + hit.b : 0;
}
console.log(second());

function orElse<T, F extends T | null | undefined>(data: T, fallback: F): NonNullable<T> | F {
  return (data ?? fallback) as NonNullable<T> | F;
}
const given = { a: "a" } as { a: string } | undefined;
function chosen(): string {
  const value = orElse(given, { a: "b" });
  return `${value.a} ${value === given}`;
}
console.log(chosen());

function alike<T, S extends T>(data: T, other: T extends Exclude<T, S> ? S : never): data is S;
function alike<T>(data: T, other: T): boolean;
function alike(...args: readonly unknown[]): unknown {
  return JSON.stringify(args[0]) === JSON.stringify(args[1]);
}
function beside(): string {
  const table = { a: 1, b: 2 } as Record<string, number>;
  const matches = [same(table, { a: 1, b: 2 }), same(table, { a: 1 })];
  return [...matches, alike(table, { a: 1, b: 2 }), alike(table, { a: 1 })].join();
}
console.log(beside());
