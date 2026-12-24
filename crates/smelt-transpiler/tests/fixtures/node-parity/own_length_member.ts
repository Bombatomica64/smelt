// A class with a property called `length`: its own body reads and writes the
// property, not a count of elements.
class Span {
  length: number;
  constructor(length: number) { this.length = length; }
  longer(by: number): number { this.length += by; return this.length; }
  twice(): number { return this.length * 2; }
  reach(): number { return new Later().length + later({ length: 5 }); }
}
function later(part: Part): number { return part.length; }
const span = new Span(3);
console.log(span.length, span.longer(2), span.twice());
span.length = 9;
console.log(span.twice(), JSON.stringify(span));
class Later { length: number = 7; get half(): number { return this.length / 2; } }
interface Part { length: number }
function local(): number {
  class Inner { length: number; constructor() { this.length = 4; } read(): number { return this.length; } }
  return new Inner().read();
}
class Row<T> { items: T[] = []; length: number = 0; add(item: T): void { this.items.push(item); this.length += 1; } }
const row = new Row<string>();
row.add("a");
row.add("b");
class Named { length = "long"; text(): string { return this.length; } }
console.log(span.reach(), new Later().half, local(), row.length, row.items.length, new Named().text());
export {};
