// A generic function read as a value, where what takes it collects its arguments.
function applyAny(fn: (...args: any) => unknown, args: readonly unknown[]): unknown {
  return fn(...args);
}
function applyList(fn: (...args: any[]) => unknown, args: readonly unknown[]): unknown {
  return fn(...args);
}
function applyNever(fn: (...args: never) => unknown, args: readonly unknown[]): unknown {
  return (fn as any)(...args);
}
function applyNumbers(fn: (...args: number[]) => unknown, args: number[]): unknown {
  return fn(...args);
}
function applyAfter(fn: (first: string, ...rest: number[]) => unknown, args: number[]): unknown {
  return fn("first", ...args);
}
function copy<T>(value: T, from: unknown[] = [], to: unknown[] = []): T {
  if (typeof value !== "object" || value === null) return value;
  const at = from.indexOf(value);
  if (at !== -1) return to[at] as T;
  from.push(value);
  if (Array.isArray(value)) {
    const items: unknown[] = [];
    to.push(items);
    for (const item of value) items.push(copy(item, from, to));
    return items as unknown as T;
  }
  const out: Record<string, unknown> = {};
  to.push(out);
  for (const [key, item] of Object.entries(value)) out[key] = copy(item, from, to);
  return out as T;
}
function pair<A, B>(first: A, second: B): [A, B] {
  return [first, second];
}
const nested = { name: "a", items: [1, { deep: true }] };
for (const apply of [applyAny, applyList, applyNever]) {
  const copied = apply(copy, [nested]) as typeof nested;
  console.log(copied, copied === nested, copied.items === nested.items);
  console.log(apply(copy, ["text"]), apply(copy, [null]), apply(copy, [[1, "x"]]));
  console.log(apply(pair, [1, "one"]), apply(pair, [["list"], { key: 1 }]));
}
const same = <T>(value: T): T => value;
console.log(applyNumbers(same, [4]), applyNumbers(pair, [1, 2]), applyAfter(pair, [7]));
