export {};
function show(name: string, f: () => unknown): void {
  try {
    console.log(name, f());
  } catch (error) {
    console.log(name, "THROWS", error instanceof Error ? error.message : "?");
  }
}
function concat(v: string | string[]): string {
  return v.concat("z").toString();
}
function indexOf(v: string | string[], x: string): number {
  return v.indexOf(x);
}
function includes(v: string | string[], x: string): boolean {
  return v.includes(x);
}
function slice(v: string | number[]): number {
  return v.slice(1).length;
}
function at(v: string | string[]): string | undefined {
  return v.at(-1);
}
function last(v: string | string[]): number {
  return v.lastIndexOf("a");
}
function each(v: Set<number> | number[]): number {
  let n = 0;
  v.forEach((x: number) => {
    n += x;
  });
  return n;
}
function keys(v: Set<string> | Map<string, number>): string[] {
  return [...v.keys()];
}
function has(v: Set<string> | Map<string, number>, k: string): boolean {
  return v.has(k);
}
function hasMaybe(v: Set<string> | Map<string, number> | null, k: string): boolean | undefined {
  return v?.has(k);
}
function clear(v: Set<string> | Map<string, number> | null): string {
  v?.clear();
  return v === null ? "null" : String(v.size);
}
function clearLists(v: Set<number> | Map<string, number> | string[]): number {
  if (Array.isArray(v)) return v.length;
  v.clear();
  return v.size;
}
function remove(v: Set<string> | Map<string, number> | undefined, k: string): boolean | undefined {
  return v?.delete(k);
}
function numbers(v: number[] | string[]): number {
  return v.push.length + v.slice(0, 1).length;
}
function joined(v: number[] | string[]): string {
  return v.join("-");
}
function text(v: Date | Map<string, number>): number {
  return v.toString().length > 0 ? 1 : 0;
}
class Box {
  set: Set<string> | Map<string, number> | null = new Set(["a", "b"]);
  reset(): void {
    this.set?.clear();
  }
}
const set = () => new Set(["a", "b"]),
  map = () =>
    new Map([
      ["a", 1],
      ["b", 2],
    ]);
show("concat string", () => concat("a"));
show("concat list", () => concat(["a"]));
show("indexOf string", () => indexOf("abc", "c"));
show("indexOf list", () => indexOf(["a", "b"], "b"));
show("includes string", () => includes("abc", "bc"));
show("includes list", () => includes(["abc"], "bc"));
show("slice string", () => slice("abc"));
show("slice list", () => slice([1, 2, 3, 4]));
show("at string", () => at("abc"));
show("at list", () => at(["x", "y"]));
show("at none", () => at([]));
show("last string", () => last("abca"));
show("last list", () => last(["a", "b"]));
show("each set", () => each(new Set([1, 2])));
show("each list", () => each([3, 4]));
show("keys set", () => keys(set()));
show("keys map", () => keys(map()));
show("has set", () => has(set(), "a"));
show("has map", () => has(map(), "z"));
show("maybe set", () => hasMaybe(set(), "a"));
show("maybe map", () => hasMaybe(map(), "z"));
show("maybe null", () => hasMaybe(null, "z"));
show("clear set", () => {
  const s = set();
  return clear(s) + s.size;
});
show("clear map", () => {
  const m = map();
  return clear(m) + m.size;
});
show("clear null", () => clear(null));
show("clear three", () => clearLists(map()));
show("clear three list", () => clearLists(["q"]));
show("remove set", () => {
  const s = set();
  return [remove(s, "a"), remove(s, "a"), s.size];
});
show("remove map", () => {
  const m = map();
  return [remove(m, "a"), m.size];
});
show("remove none", () => remove(undefined, "a"));
show("numbers", () => numbers([1, 2]));
show("joined", () => joined(["a", "b"]) + joined([1, 2]));
show("text", () => text(new Date(0)) + text(map()));
show("field", () => {
  const b = new Box();
  const held = b.set;
  b.reset();
  const m = map();
  b.set = m;
  b.reset();
  b.set = null;
  b.reset();
  return [held?.size, m.size];
});
let made = 0;
function make(text: boolean): string | number[] {
  made += 1;
  return text ? "abcd" : [1, 2, 3];
}
let step = 0;
show("made", () => [make(true).slice(step++), make(false).slice(step++), made, step]);
function tail(v: string | number[] | undefined): string | number[] | undefined {
  return v?.slice(-1);
}
show("tail", () => [tail("abc"), tail([1, 2]), tail(undefined)]);
class Text {
  body: string | string[] = "a-b";
  has(x: string): boolean {
    return this.body.includes(x);
  }
}
show("member", () => {
  const t = new Text();
  const first = t.has("-");
  t.body = ["-b"];
  return [first, t.has("-")];
});
function three(v: string | number[] | Uint8Array): number {
  return v.slice(1, 2).length;
}
show("three", () => [three("abc"), three([1]), three(new Uint8Array([1, 2, 3]))]);
