let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
class H { k = 0; constructor(public o: O) {} text(): string { return String(this.o) + `${this.o}`; } }
const h = new H(new O(1)); hook = () => { h.o = new O(h.o.n + 1); h.k += 1; }; console.log(h.text(), h.o.n, h.k);
