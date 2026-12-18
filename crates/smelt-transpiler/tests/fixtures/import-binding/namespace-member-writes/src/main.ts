import { A, B, plain, Q, readAll, unread } from "./space.ts";
console.log("importer", A.x, A.s, A.v, A.n, B.C.depth, plain);
A.x = 1000;
console.log(readAll());
console.log("unread", unread, Q.q);
