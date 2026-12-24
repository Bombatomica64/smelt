let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
interface H { o: O; k: number }
function g(h: H): number { return String(h.o).length + h.k; }
const h: H = { o: new O(1), k: 0 }; hook = () => { h.o = new O(77); h.k += 1; }; console.log(g(h), h.k);
