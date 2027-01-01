// One entry that its declared type does not hold, read where any value will do.
interface Dog {
  name: string;
}
function text(value: unknown): string {
  return `${typeof value} ${String(value)}`;
}
function kind(value: number | string | undefined): string {
  return typeof value;
}

const ages = new Map<string, number>([["ada", 1]]);
const wide: Map<string, unknown> = ages;
wide.set("k", "odd");
wide.set("n", null);
wide.set("o", { z: 1 });
console.log(ages.get("k"), ages.get("n"), ages.get("o"), ages.get("none"), ages.get("ada"));
console.log(ages.get("k") === undefined, ages.get("none") === undefined, ages.get("n") == null);
console.log(typeof ages.get("k"), typeof ages.get("ada"), `${ages.get("k")} ${ages.get("none")}`);
console.log(ages.get("k") ? "there" : "not", !ages.get("n"), !ages.get("k"), !ages.get("ada"));
console.log(ages.get("k") ?? "none", ages.get("none") ?? "none", ages.get("n") ?? "none");
console.log(JSON.stringify(ages.get("o")), text(ages.get("k")), text(ages.get("ada")));
console.log(kind(ages.get("k")), kind(ages.get("ada")), kind(ages.get("none")));
const either: number | string | undefined = ages.get("k");
console.log(either);
switch (ages.get("k") as unknown) {
  case "odd":
    console.log("the text");
    break;
  default:
    console.log("another");
}
ages.get("k");
let maybe: Map<string, number> | undefined = ages;
console.log(maybe?.get("k"), maybe?.get("ada"), maybe?.get("none"));

const dogs = new Map<string, Dog>([["a", { name: "Ada" }]]);
const things: Map<string, any> = dogs;
things.set("k", 5);
console.log(dogs.get("k"), dogs.get("a"), dogs.get("a") === dogs.get("a"));
const byDog = new Map<Dog, string>();
const bo = { name: "Bo" };
byDog.set(bo, "x");
const open: Map<Dog, unknown> = byDog;
open.set(bo, 7);
console.log(byDog.get(bo), byDog.get({ name: "Bo" }));

// A dictionary, by a name, a text and a key known when it runs.
const counts: Record<string, number> = { a: 1 };
const loose: any = counts;
loose.k = "odd";
loose.n = null;
loose.o = { z: 1 };
const key = ["k", "a"][ages.size > 9 ? 1 : 0]!;
console.log(counts.k, counts["n"], counts.a, counts.none, counts.o, counts[key]);
console.log(typeof counts.k, `${counts.k}`, counts.k === undefined, counts.n == null, !counts.n);
console.log(counts.k ?? 0, counts.none ?? 0, counts[key] ?? "none", counts.n ?? "none");
console.log(text(counts.k), text(counts.a), kind(counts.k), JSON.stringify(counts.o));
const found: number | string = counts.k ?? "none";
console.log(found);
try {
  console.log(counts.k ?? 0, counts.none ?? 0);
} catch {
  console.log("thrown");
}

// An object seen as a dictionary of numbers.
const seen: Record<string, number> = { a: 1, z: "text" } as any;
console.log(seen.z, typeof seen.z, `${seen.z}`, seen.a, seen.z ?? 0, seen.none ?? 0);

// The maps with no such entry are asked at their own type.
function isOne(from: Map<string, number>, name: string): boolean {
  return from.get(name) === 1;
}
console.log(isOne(ages, "ada"), isOne(ages, "k"), isOne(new Map([["k", 1]]), "k"));
