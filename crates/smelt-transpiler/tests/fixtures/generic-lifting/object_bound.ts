// `T extends object` names no member: the open bound lifts like an
// unconstrained parameter, and a body that only moves a `T` keeps it generic.
function firstOf<T extends object>(xs: readonly T[]): T | undefined {
  return xs[0];
}
function readKey<T extends object>(obj: T, key: keyof T): unknown {
  return obj[key];
}
function sortByKey<T extends object>(xs: readonly T[], key: keyof T): T[] {
  return xs.slice().sort((a, b) => {
    const x = a[key] as unknown as number;
    const y = b[key] as unknown as number;
    return x - y;
  });
}
function keysOf<T extends object>(obj: T): string[] {
  return Object.keys(obj);
}
function mapValues<T extends object, V>(obj: T, f: (v: T[keyof T], k: string) => V): Record<string, V> {
  const out: Record<string, V> = {};
  for (const k of Object.keys(obj)) out[k] = f(obj[k as keyof T], k);
  return out;
}
interface User { id: number; name: string }
const users: User[] = [{ id: 3, name: "c" }, { id: 1, name: "a" }];
console.log(firstOf(users)?.name);
console.log(readKey(users[0], "name"));
console.log(sortByKey(users, "id").map((u) => u.name).join(","));
console.log(keysOf({ b: 1, a: 2, 1: 3 }).join(","));
console.log(JSON.stringify(mapValues({ x: 1, y: 2 }, (v, k) => k + String(v))));
