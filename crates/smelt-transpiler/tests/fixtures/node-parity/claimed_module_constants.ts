export {};
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
const user: Record<string, string> = { age: "41" };
const name = get(user, "name");
const age = get(user, "age");
const again = age;
function label() { return name ?? "nobody"; }
function known() { return name === undefined; }
function printed() { return `${age} ${typeof age} ${again}`; }
function shout() { return name.toUpperCase(); }
function next() { return Math.max(Number(age), 1); }
console.log(label(), known(), printed());
try { console.log(shout()); } catch (error) { console.log(error instanceof TypeError); }
const right = get({ name: "ada" }, "name");
const size = () => right.length;
function shown() { return right ? `${right} ${typeof right}` : "none"; }
const held: unknown[] = [right];
console.log(size(), right, next(), shown(), held);
