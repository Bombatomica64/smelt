// What `Object.defineProperty` writes is not followed: any class used as a value may be there.
type Maker = new (...args: any[]) => { show(): string };
class A {
  show() {
    return "a";
  }
}
class B {
  show() {
    return "b";
  }
}
function Shown<T extends Maker>(Base: T) {
  return class extends Base {
    twice() {
      return this.show() + this.show();
    }
  };
}
const all: Record<string, any> = { a: A };
Object.defineProperty(all, "b", { value: B, enumerable: true });
for (const name in all) console.log(name, new (Shown(all[name]))().twice());
