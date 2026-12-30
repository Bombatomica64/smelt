// A method held in a table, a list, a dictionary or another class is called on
// what holds it. A body that uses no instance answers the same on any, and one
// that uses it only on another path is not stopped by a holder of another shape.
class Format {
  constructor(public separator: string) {}
  upper(text: string): string { return text.toUpperCase(); }
  marked(text: string): string { return text === "" ? this.separator : `${text}!`; }
  own = (text: string): string => text + this.separator;
}
const format = new Format("-");
const table = { upper: format.upper, marked: format.marked, own: format.own };
console.log(table.upper("a"), table.marked("b"), table.own("c"));
const list = [format.upper, format.marked];
console.log(list[0]("d"), list[1]("e"));
const byName: Record<string, (text: string) => string> = { up: format.upper, mark: format.marked };
console.log(byName["up"]("f"), byName.mark("g"));
class Holder {
  run = format.upper;
  mark = format.marked;
  go(text: string): string { return this.run(text) + this.mark(text); }
}
console.log(new Holder().go("h"), new Holder().run("i"), new Holder().mark("j"));
const upper = format.upper;
const marked = format.marked;
console.log(upper.call({} as any, "k"), upper.call(5 as any, "l"), upper.call(null as any, "m"));
console.log(marked.call({} as any, "n"), marked.call(5 as any, "o"));
try {
  console.log(marked.call({ separator: "+" } as any, ""), marked.call({ other: 1 } as any, "p"));
} catch (error) {
  console.log("threw", (error as Error).name);
}
