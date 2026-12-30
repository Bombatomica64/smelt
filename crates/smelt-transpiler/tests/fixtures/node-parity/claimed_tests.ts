export {};
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
interface User { name: string; age: number; admin: boolean }
const users = [{ name: "a", age: 1 } as User, { name: "b", age: 2, admin: true }, { name: "c", admin: false } as User];
// A callback that answers a boolean is only tested.
console.log(users.filter((user) => get(user, "admin")).length);
console.log(users.some((user) => get(user, "admin")), users.every((user) => get(user, "admin")));
console.log(users.find((user) => get(user, "admin"))?.name);
if (!get(users[0]!, "admin")) console.log("no");
// Read twice: only the second read needs a number.
const age = get(users[2]!, "age");
console.log(age, age ?? "none", age || 7, age && 8);
try { console.log(age.toFixed(1)); } catch (error) { console.log("caught", error instanceof TypeError); }
// Assigned in a branch.
let picked;
if (users.length > 2) picked = get(users[0]!, "name"); else picked = get(users[1]!, "name");
console.log(picked, picked.length, picked?.toUpperCase());
let total = 0;
for (const user of users) total += get(user, "age") ?? 10;
console.log(total);
// The same through a method.
class Box<T> { constructor(private o: T) {} at<K extends keyof T>(k: K): T[K] { return this.o[k]; } }
const box = new Box(users[2]!);
console.log(box.at("admin") || "guest", box.at("age") ?? "none", box.at("name")?.length, box.at("age") && 1);
const boxed = box.at("age");
console.log(boxed, box.at("age") + 1);
try { console.log(boxed.toFixed(1)); } catch (error) { console.log("caught", error instanceof TypeError); }
