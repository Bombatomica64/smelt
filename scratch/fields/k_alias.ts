let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
interface H { o: O; k: number }
function g(h: H): string { const a = h.o; return String(a) + a.n; }
const h: H = { o: new O(1), k: 0 }; hook = () => { h.o = new O(7); h.k += 1; }; console.log(g(h), h.o.n, h.k);
