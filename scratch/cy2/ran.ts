let ran = 0; const bump = () => ++ran;
class V { add(n: number): number { return n; } constructor(public w: W) {} } class W { v!: V; }
const w = new W(); try { w.v.add(bump()); } catch (e) { console.log(String(e), ran); }
