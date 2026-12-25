// An override whose answer is narrower than the member it replaces.
export {};
class Shape {
  name(): string | undefined { return undefined; }
  get tag(): string | undefined { return undefined; }
  show(): string { return `${this.name() ?? "-"} ${this.tag ?? "-"} ${this.tag?.length ?? 0} ${this.name()?.length ?? 0}`; }
  later(): string { const read = (): string => this.tag ?? "-"; const n = this.tag; return read() + (n === undefined ? "none" : n.toUpperCase()); }
}
class Named extends Shape {
  override name(): string { return "n"; }
  override get tag(): string { return "tt"; }
  own(): number { return this.tag.length + this.name().length; }
}
const shapes: Shape[] = [new Shape(), new Named()];
for (const s of shapes) console.log(s.show(), s.name() ?? "?", s.tag ?? "?", s.later());
console.log(new Named().show(), new Named().own(), new Named().later());
