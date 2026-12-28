// A callback written for a generic function reads the values it is lent, and
// takes a copy of its own where it does more than read them.
interface P { name: string; age: number; tags: string[] }
const made = (name: string, age: number): P => ({ name, age, tags: [name] });

function same<T>(xs: T[], eq: (a: T, b: T) => boolean): number {
  let count = 0;
  for (const x of xs) if (eq(x, xs[0])) count++;
  return count;
}
function each<T, R>(xs: T[], f: (x: T, i: number, all: T[]) => R): R[] {
  const out: R[] = [];
  xs.forEach((x, i) => { out.push(f(x, i, xs)); });
  return out;
}
const people = [made("a", 1), made("b", 2), made("a", 3)];

// Only read: members, elements, a comparison, several blocks, fewer parameters.
console.log(same(people, (a, b) => a.name === b.name), same(people, (a, b) => a === b));
console.log(same(["x", "y", "x"], (a, b) => a === b), same([1, 2, 1], (a, b) => a === b), same([NaN, 1], (a, b) => a === b));
console.log(each(people, (p) => p.tags[0] + p.age), each(people, (p, i, all) => p.age * i + all.length));
console.log(each(people, (p) => { if (p.age > 2) return "old"; for (const t of p.tags) if (t === "b") return t; return p.name; }));

// Assigned: the caller's value stays as it was.
console.log(each(people, (p) => { p = made("new", p.age + 1); return p.name + p.age; }), people.map((p) => p.name).join());
console.log(each([1, 2], (n) => { n += 1; return n; }), each(["s"], (s) => { s += "!"; return s; }));

// Written through: every holder of the object sees it.
console.log(each(people, (p) => { p.age += 10; p.tags.push("t"); return p.age; }), people[0].age, people[0].tags);

// Returned and stored: the object itself, not another one.
const kept: P[] = [];
const back = each(people, (p) => p);
each(people, (p) => { kept.push(p); return 0; });
console.log(back[1] === people[1], kept[2] === people[2], kept.length);

// Captured by a closure that outlives the call.
const later = each(people, (p) => () => p.name + p.age);
people[0].name = "changed";
console.log(later.map((f) => f()));

// Handed on whole.
const label = (p: P): string => `${p.name}/${p.age}`;
console.log(each(people, (p) => label(p) + label(p)));

// Used twice, and once by name after that.
const byAge = (a: P, b: P): boolean => a.age === b.age;
function twice(): string {
  const byName = (a: P, b: P): boolean => a.name === b.name;
  return `${same(people, byName)} ${same(people, byName)} ${same(people, byAge)} ${byName(people[1], people[1])}`;
}
console.log(twice());

// The callback changes the list whose element it is lent.
const shrinking = [made("p", 1), made("q", 2), made("r", 3), made("s", 4)];
console.log(each(shrinking, (p) => { shrinking.pop(); return p.name + shrinking.length; }), shrinking.length);
const swapped = [made("u", 1), made("v", 2)];
console.log(each(swapped, (p) => { swapped[0] = made("w", 9); swapped[1] = made("z", 8); return p.name + p.age; }));
export {};
