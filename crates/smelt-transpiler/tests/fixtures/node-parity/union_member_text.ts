interface Wide { v: number | string }
function eqs(o: Wide): boolean { return o.v === "x"; }
function eqn(o: Wide): boolean { return o.v !== 5; }
function text(o: Wide): string { return String(o.v) + `${o.v}`; }
function log(o: Wide): void { console.log(o.v, "a"); }
const w: Wide = { v: "x" };
console.log(eqs(w), eqn(w), text(w)); log(w);
