// A decorator that returns nothing leaves its method a direct call.
const seen: string[] = [];
function note(value: (this: any) => number, context: ClassMethodDecoratorContext): void {
  seen.push(`${context.kind} ${String(context.name)} ${context.static} ${context.private}`);
}
class Counter { n = 21; @note run(): number { return this.n; } }
console.log(new Counter().run(), seen.join());
export {};
