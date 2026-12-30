// No method here uses its instance, so none asks a call which one it names.
class Text {
  constructor(public prefix: string) {}
  upper(text: string): string { return text.toUpperCase(); }
  twice(text: string): string { return text + text; }
}
const text = new Text(">");
const table = { upper: text.upper, twice: text.twice };
console.log(table.upper("a"), table.twice("b"), text.upper.call({} as any, "c"));
