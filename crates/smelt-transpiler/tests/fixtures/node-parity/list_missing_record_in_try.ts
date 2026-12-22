// Erased code overwrites a record of a typed list. Its write never throws; the
// typed code that then reads a record that is not there does, inside its `try`.
interface User {
  name: string;
  age: number;
}
function overwrite(xs: unknown[], value: unknown): number {
  xs[1] = value;
  return xs.length;
}
function make(): User[] {
  return [{ name: "a", age: 1 }, { name: "b", age: 2 }];
}
function direct(users: User[], value: unknown): string {
  const written = overwrite(users, value);
  try {
    const user = users[1];
    return `${written} read ${user.name}`;
  } catch (error) {
    return `${written} caught ${error instanceof TypeError}`;
  }
}
function whole(users: User[], value: unknown): string {
  const written = overwrite(users, value);
  let total = 0;
  try {
    for (const user of users) {
      total += user.age;
    }
    return `${written} sum ${total}`;
  } catch (error) {
    return `${written} caught ${error instanceof TypeError}`;
  } finally {
    console.log("done");
  }
}
function elsewhere(value: unknown): string {
  const users = make();
  overwrite(users, value);
  const other = [1, 2, 3];
  let total = 0;
  for (const n of other) {
    total += n + other.length;
  }
  return `untouched ${total}`;
}

console.log(direct(make(), undefined), whole(make(), undefined), elsewhere(undefined));
console.log(direct(make(), null), whole(make(), null), elsewhere(null));
const zed: User = { name: "z", age: 9 };
console.log(direct(make(), zed), whole(make(), zed), elsewhere(zed));
