let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
interface H { o: O; s: string }
function g(h: H): void { h.s = String(h.o); }
const h: H = { o: new O(1), s: "a" }; hook = () => { h.s = "z"; h.o = new O(3); }; g(h); console.log(h.s, h.o.n);
