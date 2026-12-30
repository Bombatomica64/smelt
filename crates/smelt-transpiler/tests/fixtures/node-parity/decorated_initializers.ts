// What a decorator adds with addInitializer runs with the class or with each instance.
const registry: string[] = [];
function bound<This, A extends unknown[], R>(value: (this: This, ...args: A) => R, context: ClassMethodDecoratorContext<This, (this: This, ...args: A) => R>): void {
  context.addInitializer(function () { registry.push(`init ${String(context.name)}`); });
}
class A { x = registry.push("field"); @bound one(): number { return 1; } @bound static two(): number { return 2; } static s = registry.push("static"); }
class B extends A { @bound three(): number { return this.one() + 2; } override one(): number { return 10; } }
console.log(new A().one(), new B().three(), A.two(), registry.join());
export {};
