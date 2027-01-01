type Made = new (...args: any[]) => object;
const known: string[] = [];
function register(name: string) {
  return <T extends Made>(value: T, _context: ClassDecoratorContext): T => { known.push(name + ":" + value.name); return value; };
}
function note(name: string) { return (value: Made, _context: ClassDecoratorContext): void => { known.push(name + "." + value.name); }; }
@register("one") export class One { one = 1; twice(): number { return this.one * 2; } }
@note("n") @register("two") class Two extends One { two = 2; }
console.log(known.join(","), new Two().twice(), new Two() instanceof One, One.name);

function tag(name: string) {
  known.push("tag " + name);
  return function <T extends Made>(value: T, _context: ClassDecoratorContext) { return class extends value { tag = name; }; };
}
@tag("a") class A { a = 1; }
@tag("b") @tag("c") class B { b = 2; }
console.log((new A() as any).tag, (new B() as any).tag, new A().a, new B().b, known.slice(3).join());
