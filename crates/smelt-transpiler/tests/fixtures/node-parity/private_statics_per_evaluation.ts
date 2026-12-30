// Private statics of a class made again by each call of a function.
function make1(tag: string) {
  class Local { static #made = 0; static #name = (n: number) => tag + n; tag(): string { Local.#made += 1; return Local.#name(Local.#made); } }
  return new Local();
}
const a1 = make1("a1"); a1.tag();
console.log(a1.tag(), make1("b1").tag());
function make2(tag: string) {
  class Local {
    static #made = 0;
    static count(of: typeof Local): string { try { of.#made += 1; return `${tag}${of.#made}`; } catch (error) { return (error as Error).message; } }
    static later(): () => number { return () => Local.#made; }
  }
  return Local;
}
const a2 = make2("a2"); const b2 = make2("b2");
console.log(a2.count(a2), a2.count(a2), a2.count(b2), b2.count(b2), a2.later()(), b2.later()());
function make3(tag: string) {
  class Local {
    static #made = tag.length;
    static #twice(): number { return Local.#made * 2; }
    static read(of: typeof Local): string { try { return `${tag}${of.#made}`; } catch (error) { return (error as Error).name; } }
    static call(of: typeof Local): string { try { return `${tag}${of.#twice()}`; } catch (error) { return (error as Error).name; } }
    peek(of: typeof Local): string { try { return `${tag}${of.#made}`; } catch (error) { return (error as Error).name; } }
    static later(): () => number { return () => Local.#made; }
    static lateRead(of: typeof Local): () => string { return () => { try { return `${tag}${of.#made}`; } catch (error) { return (error as Error).name; } }; }
  }
  return Local;
}
const a3 = make3("a3"); const b3 = make3("bb");
console.log(a3.read(a3), a3.read(b3), b3.read(b3), b3.read(a3), new a3().peek(a3), new a3().peek(b3));
console.log(a3.call(a3), a3.call(b3), a3.later()(), b3.later()(), a3.lateRead(a3)(), a3.lateRead(b3)());
function make4(tag: string) {
  class Local {
    static #twice(by: number): number { return tag.length * 2 * by; }
    static call(of: typeof Local): string { try { return `${tag}${of.#twice(1)}`; } catch (error) { return (error as Error).name; } }
    static own(): number { return Local.#twice(1); }
    static self(): number { return this.#twice(3); }
    each(): number { return [1, 2].map((by) => Local.#twice(by)).reduce((a4, b4) => a4 + b4, 0); }
  }
  return Local;
}
const a4 = make4("a4"); const b4 = make4("bb");
console.log(a4.call(a4), a4.call(b4), a4.own(), b4.self(), new b4().each());
function attempt5(run: () => unknown): string {
  try { return String(run()); } catch (error) { return (error as Error).name; }
}
function make5(tag: string) {
  class Base {
    static #made = 0;
    static #next(by: number): string { this.#made += by; return `${tag}${this.#made}`; }
    static #seen(): number { return Base.#made * 10; }
    static step(): string { return this.#next(1); }
    static steps(): string { return [1, 2].map((by) => this.#next(by)).join(); }
    static seen(): number { return Base.#seen(); }
    static of(other: any): string { return other.#next(5); }
    own(): string { return [3].map((by) => Base.#next(by)).join(); }
  }
  class Sub extends Base { static again(): string { return super.step(); } }
  return { Base, Sub };
}
const a5 = make5("a5"); const b5 = make5("b5");
console.log(a5.Base.step(), a5.Base.steps(), b5.Base.step(), a5.Base.seen(), b5.Base.seen());
console.log(attempt5(() => a5.Sub.step()), attempt5(() => a5.Sub.steps()), attempt5(() => a5.Sub.again()));
console.log(attempt5(() => a5.Base.of(a5.Base)), attempt5(() => a5.Base.of(b5.Base)), attempt5(() => a5.Base.of({})), attempt5(() => a5.Base.of(a5.Sub)));
console.log(new a5.Base().own(), new a5.Sub().own(), a5.Base.step(), b5.Base.step());
export {};
