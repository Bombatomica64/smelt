// A pattern inside a rest target, also in a loop, a parameter and a declaration.
export {};
let i = 0;
[...[i]] = [1.5];
console.log(i);
const xs = [1, 2, 3];
let n = 0;
[...{ length: n }] = xs;
console.log(n);
const o = { list: [0] };
[...o.list] = xs;
console.log(o.list.join());
const ys = [7, 8];
const zs: number[][] = [[]];
[...zs[0]] = ys;
console.log(zs[0]!.join());
for (const [...[a, b]] of [
  [1, 2],
  [3, 4],
])
  console.log(a, b);
function f([...[a, b]]: number[]): void {
  console.log(a, b);
}
f([5, 6]);
const [...[c]] = [9];
console.log(c);
const [h, ...{ length: m }] = xs;
console.log(h, m);
