export {};
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
type Loose<T> = T extends any[] ? T[number] : T;
function lied<T>(): Loose<T> { return null as unknown as Loose<T>; }
interface User { name: string; age: number; admin: boolean }
const user = { age: 3 } as User;
const other = { name: "ann", age: 4, admin: false } as User;
// `?.` asks whether the value is there, whatever the checker says.
console.log(get(user, "name")?.length, get(other, "name")?.length);
console.log(get(user, "name")?.toUpperCase(), get(other, "name")?.toUpperCase());
console.log(lied<number>()?.toFixed(2), get(user, "age")?.toFixed(2));
const name = get(user, "name");
console.log(name?.length, name?.toUpperCase().length, name?.length ?? "no length");
// `||`, `&&` and `??` choose by what is there.
console.log(get(other, "admin") || "guest", get(user, "admin") ?? "unset", get(user, "admin") && "yes");
console.log((get(user, "name") || "nobody").length, (get(user, "name") ?? "none").length);
// A use that needs the type checks it, and the program can catch what it throws.
function tried(run: () => unknown): void {
  try { console.log("ran", run()); } catch (error) { console.log(error instanceof TypeError); }
}
tried(() => get(user, "name").toUpperCase());
tried(() => get(user, "name").length);
tried(() => get(other, "name").length);
tried(() => name.length);
tried(() => lied<number>() + 1);
// A result nobody reads throws nothing.
get(user, "name");
const all = [user, other].map((one) => get(one, "name") ?? "none");
console.log(all.join());
function describe(u: User): string { const n = get(u, "name"); return n === undefined ? "unnamed" : n; }
console.log(describe(user), describe(other));
let last = get(user, "name");
console.log(last);
last = "bob";
console.log(last.length);
