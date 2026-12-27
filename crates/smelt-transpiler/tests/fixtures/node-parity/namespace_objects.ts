import * as NS from "./lit.ts";
const c: any = NS;
const d: any = NS;
console.log(c === d);
c.o.n = 5;
console.log(d.o.n, NS.o.n);
function take(n: typeof NS) { n.o.n = 7; }
take(NS);
console.log(NS.o.n);
console.log(Object.keys(c).join(), new Set<unknown>([c, d, NS]).size);
