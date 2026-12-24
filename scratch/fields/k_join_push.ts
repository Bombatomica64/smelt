let hook: () => void = () => {};
class O { constructor(public n: number) {} toString(): string { hook(); return "o" + this.n; } }
const xs: O[] = [new O(1), new O(2)]; let k = 0;
hook = () => { if (k < 1) { k += 1; xs.push(new O(3)); } }; console.log(xs.join("-"), xs.length);
