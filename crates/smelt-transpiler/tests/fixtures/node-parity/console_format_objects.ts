// What a directive reads of an object: `toJSON` with its key, getters, absent
// fields, cycles, and the built-in objects.
class Keyed { toJSON(key: string) { return `at:${key}`; } }
class Self { a = 1; toJSON() { return this; } }
class Link { next: Link | null = null; constructor(readonly name: string) {} }
class Amount { constructor(readonly n: number) {} [Symbol.toPrimitive](hint: string) { return hint === "number" ? this.n : `n=${this.n}`; } }

const given = (format: string) => format;
const formats = ["%s", "%d", "%i", "%f", "%j", "%O", "%o"];
let runs = 0;
const drawn = { a: 1, get b() { runs += 1; return "got"; } };
const ring = new Link("one");
ring.next = new Link("two");
ring.next.next = ring;
const day = new Date(Date.UTC(2024, 1, 29, 12));
const map = new Map<string, number[]>([["a", [1]], ["b", []]]);
const set = new Set([{ a: 1 }]);

for (const format of formats) {
  const spec = given(format);
  console.log(spec, new Keyed());
  console.log(spec, { in: new Keyed(), list: [new Keyed()] });
  console.log(spec, new Self());
  console.log(spec, new Amount(3));
  console.log(spec, drawn);
  console.log(spec, day);
  console.log(spec, { day, days: [day] });
  console.log(spec, map);
  console.log(spec, { map, set });
}
console.log(runs);
console.log(given("%j"), ring);
console.log(given("%s"), ring);
console.log(given("%j|%s"), [ring], "after");
for (const value of [5n]) {
  console.log(given("%d %i %s"), value, value, value);
  try {
    console.log(given("%j"), value);
  } catch (error) {
    console.log(error instanceof TypeError);
  }
  try {
    console.log(given("%j"), { value });
  } catch (error) {
    console.log(error instanceof TypeError, (error as Error).message);
  }
}
