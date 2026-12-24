let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
const m = new Map<string, O>([["a", new O(1)]]);
hook = () => { m.set("b", new O(2)); }; console.log(String(m.get("a")), m.size);
