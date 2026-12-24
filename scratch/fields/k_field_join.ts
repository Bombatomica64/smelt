let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
interface H { xs: O[]; k: number }
function g(h: H): string { return h.xs.join("-"); }
const h: H = { xs: [new O(1), new O(2)], k: 0 }; hook = () => { h.k += 1; h.xs = []; }; console.log(g(h), h.xs.length, h.k);
