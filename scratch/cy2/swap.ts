class V { constructor(public k: number) {} add(n: number): number { return n + this.k; } } class W { v: V = new V(1); }
const w = new W(); const swap = () => { w.v = new V(100); return 1; };
console.log(w.v.add(swap()));
