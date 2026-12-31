// Decorators with type parameters of their own, on every kind of member.
interface Named { name: string }
const log: string[] = [];
function method<This extends Named, Args extends unknown[], R>(value: (this: This, ...args: Args) => R, context: ClassMethodDecoratorContext<This, (this: This, ...args: Args) => R>) {
  context.addInitializer(function (this: This) { log.push(`method starts`); });
  return function (this: This, ...args: Args): R { log.push(`${this.name}.${String(context.name)}(${args.join()})`); return value.call(this, ...args); };
}
function getter<This extends Named, V>(value: (this: This) => V, context: ClassGetterDecoratorContext<This, V>) {
  return function (this: This): V { log.push(`${this.name} reads ${String(context.name)}`); return value.call(this); };
}
function kept<This extends Named, V>(target: ClassAccessorDecoratorTarget<This, V>, context: ClassAccessorDecoratorContext<This, V>): ClassAccessorDecoratorResult<This, V> {
  return { set(this: This, value: V) { log.push(`${this.name}.${String(context.name)} is set`); target.set.call(this, value); } };
}
function field<This extends Named, V>(_value: undefined, context: ClassFieldDecoratorContext<This, V>) {
  context.addInitializer(function (this: This) { log.push(`${this.name} has it: ${context.access.has(this)}`); });
  return function (this: This, value: V): V { log.push(`${this.name} begins`); return value; };
}
class Person {
  name = "ada";
  @field age = 36;
  @kept accessor mood: string = "ok";
  @getter get label(): string { return `${this.name}/${this.age}`; }
  @method greet(other: string, times: number): string { return `${this.name} to ${other}`.repeat(times); }
}
const p = new Person(); p.mood = "well";
console.log(p.greet("bob", 2), p.label.length, p.mood, p.age + 1);
console.log(log.join("; "));
export {};
