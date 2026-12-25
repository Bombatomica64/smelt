// A format the running program chooses, over arguments that all have a type:
// each directive is answered at that type.
class Named { x = 1; toString() { return "named!"; } }
class Plain { x = 1; inner = { deep: 1 }; }
class Priced { constructor(readonly cents: number) {} valueOf() { return this.cents / 100; } }
class Tagged { constructor(readonly tag: string) {} toJSON() { return `<${this.tag}>`; } }
class Wrapped { constructor(readonly tag: string) {} toJSON() { return { tag: this.tag, by: "json" }; } }
class Special extends Plain { more = [1, 2]; }
class Counted { reads = 0; get next() { this.reads += 1; return this.reads; } }
interface Tree { label: string; note?: string; kids: Tree[]; }

const given = (format: string) => format;
const formats = ["%s", "%d", "%i", "%f", "%j", "%O", "%o"];
const tree: Tree = { label: "a\"b", kids: [{ label: "c", note: "n", kids: [{ label: "d", kids: [{ label: "e", kids: [] }] }] }] };
const lacking: { a: number | undefined; b: string | null; c?: boolean } = { a: undefined, b: null };
const pair: [number, string] = [1, "two"];
const grid = [[1, 2], [3, -0]];
const numbers = [NaN, Infinity, 1e21, 0.1, -0];
const optional: (string | undefined)[] = ["x", undefined];
const lines = { text: "a\nb\t'\u0001é€", long: "x".repeat(20) };
const counted = new Counted();

for (const format of formats) {
  const spec = given(format);
  console.log(spec, "text", "text");
  console.log(spec, 42.9, -0);
  console.log(spec, true);
  console.log(spec, tree);
  console.log(spec, lacking, lacking);
  console.log(spec, pair);
  console.log(spec, grid, []);
  console.log(spec, numbers);
  console.log(spec, optional);
  console.log(spec, lines);
  console.log(spec, new Named());
  console.log(spec, new Plain());
  console.log(spec, new Priced(250));
  console.log(spec, new Tagged("t"));
  console.log(spec, new Wrapped("t"));
  console.log(spec, new Special());
  console.log(spec, [new Tagged("in"), new Tagged("list")]);
  console.log(spec, { held: new Wrapped("in"), named: new Named() });
  console.log(spec, [new Named(), new Named()]);
  console.log(spec, counted);
}
console.log(counted.reads);
