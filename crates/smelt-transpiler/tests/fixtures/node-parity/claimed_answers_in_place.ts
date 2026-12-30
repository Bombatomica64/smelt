export {};
// What a call answers is read at its claimed type where the call is written.
interface User { name: string; age: number; ok: boolean; note?: string }
const get = <T, K extends keyof T>(object: T, key: K): T[K] => object[key];
const user: User = { name: "ann", age: 3, ok: true };
let calls = 0;
function counted<T, K extends keyof T>(object: T, key: K): T[K] {
  calls += 1;
  return object[key];
}
const word: string = counted(user, "name");
console.log(word, word.length, counted(user, "age") + 1, counted(user, "ok") ? "yes" : "no", calls);

// The order of the calls is the order they are written in.
const order: string[] = [];
function noted<T, K extends keyof T>(object: T, key: K): T[K] {
  order.push(key as string);
  return object[key];
}
const both = noted(user, "name") + String(noted(user, "age")) + noted(user, "name").toUpperCase();
console.log(both, order.join());

// In a loop, in a branch, in a callback, and read twice.
let total = 0;
for (let round = 0; round < 3; round += 1) total += get(user, "age");
console.log(total, total > 5 ? get(user, "name") : "none", [1, 2].map((by) => get(user, "age") * by));
const age = get(user, "age");
console.log(age + age, age);

// A missing one is caught, and what follows it does not run.
const partial = {} as User;
try {
  console.log(get(partial, "name").length);
} catch (error) {
  console.log((error as Error).name);
}
function upper(one: User): string { return get(one, "name").toUpperCase(); }
for (const one of [user, partial]) {
  try {
    console.log(upper(one));
  } catch (error) {
    console.log((error as Error).name);
  }
}
console.log(get(partial, "age") + 1, get(partial, "ok") ? "yes" : "no", get(partial, "note") ?? "no note");
