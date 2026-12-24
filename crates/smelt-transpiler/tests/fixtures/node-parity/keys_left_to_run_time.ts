// `Pick` and `Omit` over keys only the run knows: the result has the keys the
// call found, whatever the type names.
interface User { name: string; age: number; tag?: string }
function pick<T extends object, K extends keyof T>(obj: T, keys: readonly K[]): Pick<T, K> {
  return keys.reduce((acc, key) => { if (Object.prototype.hasOwnProperty.call(obj, key)) acc[key] = obj[key]; return acc; }, {} as Pick<T, K>);
}
function omit<T extends object, K extends keyof T>(obj: T, keys: readonly K[]): Omit<T, K> {
  const out = { ...obj };
  for (const key of keys) delete out[key];
  return out;
}
function picks(): void {
  const some: ("a" | "b")[] = ["a"];
  const src = { a: 2, b: 3 };
  const part = pick(src, some);
  console.log(JSON.stringify(part), part.a, part.b, Object.keys(part).length, "b" in part);
  console.log(part.a + 1);
  const user: User = { name: "Ann", age: 4 };
  const fields: ("name" | "age")[] = ["name"];
  const named = pick(user, fields);
  console.log(JSON.stringify(named), named.name.length, named.age);
  const both = ["a", "b"] as const;
  const all = pick(src, both);
  const total: number = all.a + all.b;
  console.log(total, JSON.stringify(all), JSON.stringify(pick(src, ["b"])));
  console.log(JSON.stringify(pick({ a: 1, b: "x" }, ["zz"] as any)));
}
picks();

function omits(): void {
  const src = { a: 2, b: 3, c: "x" };
  const some: ("a" | "b")[] = ["a"];
  const rest = omit(src, some);
  console.log(JSON.stringify(rest), rest.c, Object.keys(rest).length);
  console.log(JSON.stringify(omit(src, ["zz"] as any)));
  console.log(JSON.stringify(omit(src, ["a", "b"])), JSON.stringify(omit(src, ["c"] as const)));
}
omits();


// The object is written in place as the argument.
function inline(): void {
  const some: ("x" | "y")[] = ["x"];
  const got = pick({ x: 1, y: 2, z: 3 }, some);
  console.log(JSON.stringify(got), got.y === undefined, got.x + 1, Object.keys(got).length);
  try { console.log(got.y.toFixed(1)); } catch (e) { console.log(e instanceof TypeError); }
  const rest = omit({ x: 1, y: 2, z: 3 }, some);
  console.log(JSON.stringify(rest), rest.z);
  const table: Record<string, number> = { x: 4, w: 5 };
  const chosen = pick(table, some);
  console.log(JSON.stringify(chosen), chosen.x, chosen.y);
}
inline();
