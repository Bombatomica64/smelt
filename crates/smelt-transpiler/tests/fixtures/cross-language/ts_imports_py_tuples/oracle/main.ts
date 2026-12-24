import { corner, distinct, norm } from "./grid.ts";
const p: [number, number] = [1, 2];
const q = p;
q[0] = 5;
console.log(p[0], p === q, norm(p), distinct());
const c = corner();
console.log(c[0] + c[1], norm(c));
