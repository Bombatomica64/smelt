// A `Dog[]` an `Animal` got into through `Animal[]`, used by operations that
// never hand the `Animal` to code typed for a `Dog`.
class Animal {
  v: number;
  constructor(v: number) {
    this.v = v;
  }
}
class Dog extends Animal {
  tricks = 1;
}
// Dogs 1 and 2, then the animal, then dog 3.
function made(): Dog[] {
  const dogs: Dog[] = [new Dog(1), new Dog(2)];
  const animals: Animal[] = dogs;
  animals.push(new Animal(9));
  dogs.push(new Dog(3));
  return dogs;
}
// The numbers of a list, read at the wide type.
function all(xs: Animal[]): string {
  let text = "";
  for (const x of xs) text += x.v;
  return text;
}
const cases: [string, () => unknown][] = [
  ["length", () => made().length],
  ["indexOf", () => { const xs = made(); return xs.indexOf(xs[3]); }],
  ["indexOf from", () => { const xs = made(); return [xs.indexOf(xs[0], 1), xs.indexOf(xs[3], 1), xs.indexOf(xs[3], -1)].join(); }],
  ["lastIndexOf", () => { const xs = made(); return xs.lastIndexOf(xs[0]); }],
  ["lastIndexOf from", () => { const xs = made(); return [xs.lastIndexOf(xs[3], 2), xs.lastIndexOf(xs[1], 2)].join(); }],
  ["includes", () => { const xs = made(); return [xs.includes(xs[3]), xs.includes(new Dog(1))].join(); }],
  ["find", () => made().find((x) => x.v === 2)?.v],
  ["findIndex", () => made().findIndex((x) => x.v === 2)],
  ["findLast", () => made().findLast((x) => x.tricks === 1)?.v],
  ["findLastIndex", () => made().findLastIndex((x) => x.v === 3)],
  ["some", () => made().some((x) => x.v === 1)],
  ["every", () => made().every((x) => x.v > 1)],
  ["for-of", () => { let seen = ""; for (const x of made()) { seen += x.v; if (x.v === 2) break; } return seen; }],
  ["slice", () => made().slice(0, 2).map((x) => x.v).join()],
  ["slice end", () => made().slice(-1).map((x) => x.v).join()],
  ["at", () => made().at(-1)?.v],
  ["clear", () => { const xs = made(); xs.length = 0; xs.push(new Dog(8)); return all(xs); }],
  ["pop", () => { const xs = made(); xs.pop(); xs.pop(); return xs.map((x) => x.v).join(); }],
  ["shift", () => { const xs = made(); xs.shift(); return all(xs); }],
  ["splice", () => { const xs = made(); xs.splice(2, 1); return xs.map((x) => x.v).join(); }],
  ["splice beside", () => { const xs = made(); const out = xs.splice(0, 2, new Dog(7)); return out.map((x) => x.v).join() + " " + all(xs); }],
  ["reverse", () => { const xs = made(); xs.reverse(); return all(xs) + xs[0].v; }],
  ["fill", () => { const xs = made(); xs.fill(new Dog(5)); return xs.map((x) => x.v).join(); }],
  ["fill some", () => { const xs = made(); xs.fill(new Dog(5), 0, 1); return all(xs); }],
  ["copyWithin", () => { const xs = made(); xs.copyWithin(0, 2); return all(xs); }],
  ["store", () => { const xs = made(); xs[2] = new Dog(6); return xs.map((x) => x.v).join(); }],
  ["unshift", () => { const xs = made(); xs.unshift(new Dog(0)); return all(xs); }],
  ["concat", () => { const xs = made(); const wide: Animal[] = xs; return all(wide.concat(xs)); }],
  ["spread", () => { const wide: Animal[] = [...made()]; return all(wide); }],
];
for (const [name, body] of cases) console.log(name, body());

// Inside the `try` they stand in.
function tried(): string {
  const xs = made();
  let seen = "";
  try {
    seen += xs.indexOf(xs[3]);
    seen += xs.includes(xs[1]);
    seen += xs.find((x) => x.v === 2)?.v;
    seen += xs.some((x) => x.v === 1);
    seen += xs.slice(0, 1).length;
    xs.reverse();
    xs.splice(1, 1);
    seen += xs.map((x) => x.v).join();
  } catch {
    seen += "caught";
  }
  return seen;
}
console.log("tried", tried());
