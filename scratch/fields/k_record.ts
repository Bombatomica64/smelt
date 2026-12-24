let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
const m: Record<string, O> = { a: new O(1) };
hook = () => { m["b"] = new O(2); }; console.log(String(m["a"]), Object.keys(m).length);
