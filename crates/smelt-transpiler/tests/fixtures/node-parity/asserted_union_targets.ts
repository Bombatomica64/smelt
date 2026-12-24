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

// `+=` on a place no test narrows joins the text of whichever object it holds.
type Many = string | Map<string, number> | number[] | [number, string] | RegExp | Promise<number>;
function append(items: Many[], index: number): Many {
  items[index] += "!";
  (items[index] as string) += "?";
  return items[index];
}
const many: Many[] = ["s", [1, 2], [3, "t"], /ab/g, Promise.resolve(1)];
for (let index = 0; index < many.length; index++) console.log(append(many, index));
