// The declared union decides, whatever the assertion says.
interface Wide { v: number | string }
const o: Wide = { v: "4" };
(o.v as number) += 1;
console.log(o.v, typeof o.v);
(o.v as number)++;
console.log(o.v, typeof o.v);
(o.v as number) -= 2;
console.log(o.v, (o.v as number)--, o.v);
let n: number | string = "7" as number | string;
(n as number) += 1;
console.log(n, typeof n);
(n as number) *= 2;
console.log(n, typeof n);
let either: number | bigint = 2n as number | bigint;
either++;
console.log(either);
