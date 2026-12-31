// The decorator of a field answers a function its first value goes through.
function trimmed(_value: undefined, _context: ClassFieldDecoratorContext) {
  return function (value: string): string { return value.trim(); };
}
function plus(by: number) {
  return function (_value: undefined, _context: ClassFieldDecoratorContext) {
    return (value: number): number => value + by;
  };
}
const seen: string[] = [];
function noted(_value: undefined, context: ClassFieldDecoratorContext): void {
  seen.push(`${context.kind} ${String(context.name)} ${context.static} ${context.private}`);
}
class Form {
  @trimmed name = "  ada ";
  @plus(1) @plus(10) count = 5;
  @noted plain: string[] = ["a"];
  @plus(100) static total = 1;
  @noted static #hidden = 3;
  @plus(2) #own = 1;
  constructor(readonly tag: string) {}
  sum(): number { return this.count + this.#own + Form.#hidden; }
}
class Wide extends Form { @plus(1000) extra = this.count; }
const form = new Form("t");
console.log(JSON.stringify(form.name), form.count, form.plain.join(), Form.total, form.sum(), form.tag);
const wide = new Wide("w");
console.log(wide.extra, wide.count, Object.keys(wide).join());
wide.count += 1; form.plain.push("b");
console.log(wide.count, form.count, form.plain.length, new Form("u").plain.length);
console.log(seen.join("; "));
export {};
