export {};
type Kind<V> = V extends string ? string : number;
// The cast is false for a number: the text is answered, and a `number` claimed.
function pick<V extends string | number>(value: V, text: string): Kind<V> {
  return (text + text) as unknown as Kind<V>;
}
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
const other = pick(4, "7");
const words: Record<string, string> = { b: "two" };

// Every use of these literals takes any value.
console.log([other], { other });
console.log(JSON.stringify({ z: 1, other, a: [other] }), JSON.stringify([get(words, "x"), "end"]));
console.log(Object.keys({ z: get(words, "b"), a: get(words, "b") }), { in: { other } });
console.log(other === other ? [other] : [1]);

// So does every use of these variables: a write into the object is none.
function written(): string {
  const o = { b: 1, other: pick(4, "7"), last: pick(5, "8") };
  o.other = 5;
  o["b"] = 2;
  return JSON.stringify(o);
}
function listed(): void {
  const xs = [pick(4, "7")];
  xs[1] = 3;
  console.log(xs, [xs, { xs }]);
  const mixed = [pick(4, "7"), 2];
  mixed[1] = 3;
  const again = mixed;
  again[2] = 4;
  console.log(mixed, again);
}
console.log(written());
listed();

// These entries are read as the type claimed.
function counted(): string {
  const o = { other };
  return o.other.toFixed(1);
}
function summed(): number {
  const mixed = [1, other];
  return Number(mixed[1]!.toFixed(1));
}
function named(own: { name: string }): number { return own.name.length; }
for (const run of [counted, summed, () => named({ name: pick("a", "x") })]) {
  try { run(); console.log("went on"); } catch (error) { console.log(error instanceof TypeError); }
}
const own = { right: pick("am", "x"), b: 1 };
own.b = 5;
own.right = own.right + "!";
console.log(JSON.stringify(own), own.right.length);

// A list that exists already stays the same list.
function same(c: boolean): void {
  const held = [1];
  const xs = c ? held : [other];
  xs.push(2);
  console.log(held, xs === held);
}
same(true);
function seen(c: boolean): void {
  const held = [1];
  const xs = c ? held : [other];
  held.push(2);
  console.log(xs, xs === held);
}
seen(true);
seen(false);

// A missing entry in a literal of a type with no room for it converts, as an argument does.
const flags: Record<string, boolean> = { a: true };
function on(flag: { on: boolean }): string { return flag.on ? "on" : "off"; }
console.log(on({ on: get(flags, "a") }), on({ on: get(flags, "x") }));
const texts: string[] = [get(words, "b"), get(words, "x")];
console.log(texts.length, texts[0]);
