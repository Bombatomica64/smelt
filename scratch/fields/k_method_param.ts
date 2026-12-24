let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
interface H { o: O; k: number }
class T { one(h: H): string { return `${h.o}${h.k}`; } }
const h: H = { o: new O(1), k: 0 }; hook = () => { h.o = new O(7); h.k += 1; }; console.log(new T().one(h), h.k);
