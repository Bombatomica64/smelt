function same<C extends abstract new (...a: any[]) => any>(value: C, _c: ClassDecoratorContext): C { return value; }
function plus(value: (this: any) => number, _c: ClassGetterDecoratorContext) { return function (this: any): number { return value.call(this) + 1; }; }
@same export class Getter { n = 1; @plus get twice(): number { return this.n * 2; } }
console.log(new Getter().twice);
function arrow(_value: (this: any) => string, _c: ClassMethodDecoratorContext): () => string { return () => "arrow"; }
@same export class Method { @arrow run(): string { return "own"; } }
console.log(new Method().run());
function tens(value: ClassAccessorDecoratorTarget<any, number>, _c: ClassAccessorDecoratorContext) { return { get(this: any): number { return value.get.call(this) * 10; } }; }
@same export class Stored { @tens accessor n = 1; }
console.log(new Stored().n);
