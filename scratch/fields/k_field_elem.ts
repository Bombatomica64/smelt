let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
interface H { xs: O[]; k: number }
function g(h: H): string { return String(h.xs[0]) + `${h.xs[1]}`; }
const h: H = { xs: [new O(1), new O(2)], k: 0 }; hook = () => { h.xs.push(new O(7)); h.k += 1; }; console.log(g(h), h.xs.length, h.k);
