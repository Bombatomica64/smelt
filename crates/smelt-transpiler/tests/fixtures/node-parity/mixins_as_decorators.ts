type Ctor<T> = new (...args: any[]) => T;
interface Timed { createdAt: number; age(): number; }
function timed<T extends Ctor<{ name: string }>>(Base: T, _context: ClassDecoratorContext) {
  abstract class Mixed extends Base implements Timed {
    createdAt = 5;
    age(): number { return 10 - this.createdAt; }
    label(): string { return this.name + "!"; }
    override toString(): string { return "Timed(" + super.toString() + ")"; }
  }
  return Mixed;
}
@timed
class User { constructor(public name: string) {} toString(): string { return "User " + this.name; } static create(name: string): User { return new User(name); } }
const user = User.create("ann");
console.log(String(user), (user as User & Timed).age(), user instanceof User, user.constructor === User);
const list: User[] = [new User("b"), new User("c")];
console.log(list.map((one) => one.name).join(), JSON.stringify(list));

type Made = new (...args: any[]) => object;
function once<T extends Made>(Base: T, _context: ClassDecoratorContext) {
  let instance: object | undefined;
  return class extends Base { constructor(...args: any[]) { super(...args); if (!instance) instance = this; return instance as any; } };
}
@once class Config { values: string[] = []; }
new Config().values.push("a");
console.log(new Config().values.length, new Config() === new Config());

const log: string[] = [];
function sub(value: any, context: any): any { log.push("dec " + context.name); return class extends value { extra = 1; }; }
function plain(value: Function, _context: ClassDecoratorContext) { log.push("plain " + value.name); }
function frozen<T extends Made>(value: T, _context: ClassDecoratorContext) { Object.freeze(value); return value; }
@sub class X { own = 2; me(): string { return "me"; } }
@plain @frozen class Y { y = 1; }
console.log((new X() as any).extra, new X().own, new X().me(), new Y().y, log.join());
