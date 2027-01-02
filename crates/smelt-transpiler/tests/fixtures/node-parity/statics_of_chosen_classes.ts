type Maker = new (...args: any[]) => { show(): string };
class A { show() { return "a"; } }
class B { show() { return "b"; } }
let made = 0;
function Marked<T extends Maker>(Base: T, { mark }: { mark: string }, ...more: string[]) {
  class Louder extends Base {
    static loud = true;
    static order = ++made;
    static get twice() { return this.order * 2; }
    static next() { return this.order + 1; }
    static { made += 10; }
    size = 1;
    show() { return super.show() + mark + more.join("-"); }
  }
  return Louder;
}
function told(run: () => unknown) {
  try { return String(run()); } catch (error) { return (error as Error).name + ": " + (error as Error).message; }
}
const both = [A, B, A].map((one, index) => Marked(one, { mark: "#" }, String(index), "z"));
for (const Made of both) console.log(new Made().show(), new Made().size, Made.loud, Made.order, Made.twice, Made.next(), Made.name);
console.log(both[0] === both[2], new both[0]!() instanceof both[2]!, new both[0]!() instanceof A);
const any: any = Marked;
console.log(told(() => any(undefined, { mark: "!" })));
console.log(told(() => any(5, { mark: "!" }, "x")));
console.log(told(() => new (any(B, { mark: "!" }))().show()));
// An argument left out that the function takes apart.
console.log(told(() => any(A)).startsWith("TypeError"), told(() => any(B)).startsWith("TypeError"), told(() => any(5)).startsWith("TypeError"));
