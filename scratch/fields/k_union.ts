let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
interface H { o: O | string; k: number }
function g(h: H): string { return String(h.o); }
const h: H = { o: new O(1), k: 0 }; hook = () => { h.o = "w"; h.k += 1; }; console.log(g(h), h.k);
