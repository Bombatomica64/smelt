// A method with a rest parameter overridden in a subclass, and an optional
// function field called after narrowing.
class Joiner<T> {
  onJoin?: (text: string, first: T) => string;
  constructor(readonly mark: string) {}
  join(first: T, ...rest: T[]): string {
    const text = [first, ...rest].map(String).join(this.mark);
    if (this.onJoin) return this.onJoin(text, first);
    return text;
  }
  all(...lists: T[][]): number { return lists.reduce((sum, list) => sum + list.length, 0); }
}
class Loud extends Joiner<string> {
  join(first: string, ...rest: string[]): string { return super.join(first, ...rest).toUpperCase(); }
  all(...lists: string[][]): number { return super.all(...lists, ["extra"]); }
}
class Wide extends Joiner<number> { join(...every: number[]): string { return `${every.length}:${super.join(every[0], ...every.slice(1))}`; } }
const loud: Joiner<string> = new Loud("-");
console.log(loud.join("a", "b", "c"), loud.all(["x"], ["y", "z"]));
loud.onJoin = (text, first) => `${first}(${text})`;
console.log(loud.join("a", "b"));
const wide: any = new Wide("+");
console.log(wide.join(1, 2, 3), wide.join(7), wide.all([1], [2, 3]));
const hooks: { tap?: (value: number) => number } = {};
if (hooks.tap) console.log("never");
hooks.tap = (value) => value * 2;
const tapped: any = hooks;
console.log(hooks.tap ? hooks.tap(4) : 0, tapped.tap(5));
const plain: Joiner<unknown> = new Joiner("/");
if (plain.onJoin === undefined) plain.onJoin = (text, first) => `${text}|${String(first)}`;
if (plain.onJoin) console.log(plain.onJoin("t", 3), plain.join(1, "x", true));
