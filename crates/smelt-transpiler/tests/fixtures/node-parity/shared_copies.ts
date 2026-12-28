function purry(fn: (...args: never) => unknown, args: readonly unknown[]): unknown {
  return (fn as any)(...args);
}
function copy<T>(value: T, from: unknown[] = [], to: unknown[] = []): T {
  if (typeof value !== "object" || value === null) return value;
  const at = from.indexOf(value);
  if (at !== -1) return to[at] as T;
  from.push(value);
  return Array.isArray(value) ? copyList(value, from, to) : copyObject(value, from, to);
}
function copyList<T extends readonly unknown[]>(value: T, from: unknown[], to: unknown[]): T {
  const out: unknown[] = [];
  to.push(out);
  for (const [i, item] of value.entries()) out[i] = copy(item, from, to);
  return out as unknown as T;
}
function copyObject<T extends object>(value: T, from: unknown[], to: unknown[]): T {
  const out: Record<string, unknown> = {};
  to.push(out);
  for (const [k, v] of Object.entries(value)) out[k] = copy(v, from, to);
  return out as T;
}
export function clone<T>(value: T): T;
export function clone(): <T>(value: T) => T;
export function clone(...args: readonly unknown[]): unknown {
  return purry(copy, args);
}
const shared = { a: 1 };
const list = [{ b: shared }, { b: shared }];
const cloned = clone(list);
console.log(cloned[0]?.b === cloned[1]?.b, cloned[0]?.b === list[0]?.b, cloned);
