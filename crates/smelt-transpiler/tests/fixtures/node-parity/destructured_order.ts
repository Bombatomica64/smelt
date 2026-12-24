// The order in which a destructuring assignment reads and writes.
export {};
class Node2 {
  constructor(
    public value: number,
    public next: Node2 | null,
  ) {}
}
function sum(start: Node2): string {
  let node: Node2 | null = start;
  let value = 0;
  let out = "";
  while (node !== null) {
    ({ next: node, value } = node);
    out += value + ";";
  }
  return out;
}
console.log(sum(new Node2(1, new Node2(2, new Node2(3, null)))));
function order(): void {
  let a = 1;
  let b = 0;
  [a, b = a] = [5];
  console.log(a, b);
  let i = 0;
  const xs = [0, 0, 0];
  [i, xs[i]] = [2, 9];
  console.log(i, xs.join());
  let x = 1;
  let y = 2;
  let z = 3;
  [x, y, z] = [y, z, x];
  console.log(x, y, z);
  [xs[0], xs[2]] = [xs[2]!, xs[0]!];
  console.log(xs.join());
}
order();
const log: string[] = [];
const say = (n: number): number => {
  log.push("d" + n);
  return n;
};
let p = 0;
let q = 0;
[p = say(1), q = say(2)] = [7, undefined] as [number?, number?];
console.log(p, q, log.join());
// The pattern writes the variable its value is read from.
interface Link {
  value: number;
  next: Link;
}
function walk(): string {
  const last = { value: 3 } as Link;
  last.next = last;
  let link: Link = { value: 1, next: { value: 2, next: last } };
  let value = 0;
  const seen: number[] = [];
  for (let i = 0; i < 3; i++) {
    ({ next: link, value } = link);
    seen.push(value);
  }
  return seen.join();
}
console.log(walk());
