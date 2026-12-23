// The object and the key of a write are the ones named where they were
// evaluated, whatever the value or a later argument writes.

function elementKey(): string {
  const xs = [1, 2, 3];
  let i = 0;
  xs[i] = (i = 2, 7);
  return `${xs.join()} ${i}`;
}
function listReceiver(): string {
  let xs = [1];
  const first = xs;
  xs.push((xs = [], 4));
  return `${first.join()} | ${xs.join()}`;
}
function recordKey(): string {
  const counts: Record<string, number> = {};
  let k = "a";
  counts[k] = (k = "b", 1);
  return `${Object.keys(counts).join()} ${k}`;
}
function fieldReceiver(): string {
  let o = { v: 1 };
  const first = o;
  o.v = (o = { v: 5 }, 9);
  return `${first.v} ${o.v}`;
}
function mapAndSetReceiver(): string {
  let m = new Map<string, number>();
  const firstMap = m;
  m.set("a", (m = new Map(), 1));
  let s = new Set<number>();
  const firstSet = s;
  s.add((s = new Set([8]), 1));
  return `${firstMap.size} ${m.size} ${firstSet.size} ${s.has(1)}`;
}
function compound(): string {
  const xs = [1, 2, 3];
  let i = 0;
  xs[i] += (i = 2, 7);
  return `${xs.join()} ${i}`;
}
function steps(): string {
  const xs = [1, 2, 3];
  let i = 0;
  xs[i] = i++;
  xs[i++] = i;
  xs[i++] = i++;
  return `${xs.join()} ${i}`;
}
function nestedWrites(): string {
  const xs = [1, 2, 3];
  let i = 0;
  xs[i] = i === 0 ? (i = 1, 5) : 6;
  xs[i] = ((): number => {
    if (i > 0) {
      i = 2;
    }
    return 4;
  })();
  return `${xs.join()} ${i}`;
}
class Link {
  next: Link | null = null;
  constructor(public v: number) {}
}
function chainedLinks(): string {
  let n = new Link(1);
  const first = n;
  n.next = n = new Link(2);
  return `${first.next!.v} ${n.next === null}`;
}
function loopUpdate(): string {
  const xs: number[] = [];
  let i = 0;
  for (let k = 0; k < 3; xs[i] = (i += 1, k), k++) {}
  return `${xs.join()} ${i}`;
}
function throughClosure(): string {
  let xs = [1];
  let i = 0;
  const first = xs;
  const reset = (): number => {
    xs = [5, 6];
    i = 1;
    return 4;
  };
  xs.push(reset());
  const second = xs;
  i = 0;
  xs[i] = reset();
  return `${first.join()} | ${second.join()} | ${xs.join()} | ${i}`;
}
function fieldKey(): string {
  const o = { i: 0 };
  const xs = [1, 2, 3];
  const bump = (): number => {
    o.i = 2;
    return 7;
  };
  xs[o.i] = bump();
  return `${xs.join()} ${o.i}`;
}
function lengthWrite(): string {
  let xs = [1, 2, 3];
  const first = xs;
  xs.length = (xs = [4, 5, 6], 1);
  return `${first.join()} | ${xs.join()}`;
}
// Nothing later writes an operand here: no copy is made.
function plain(xs: number[], i: number, v: number): void {
  xs[i] = v + 1;
  xs.push(v);
}

let board = [1, 2, 3];
let at = 0;
let totals: Record<string, number> = { a: 1 };
const firstTotals = totals;
function advance(): number {
  at = 2;
  return 7;
}
function replaceTotals(): number {
  totals = { z: 9 };
  return 5;
}
function replaceBoard(): number {
  board = [0];
  return 6;
}

console.log(elementKey());
console.log(listReceiver());
console.log(recordKey());
console.log(fieldReceiver());
console.log(mapAndSetReceiver());
console.log(compound());
console.log(steps());
console.log(nestedWrites());
console.log(chainedLinks());
console.log(loopUpdate());
console.log(throughClosure());
console.log(fieldKey());
console.log(lengthWrite());
const untouched = [1];
plain(untouched, 0, 4);
console.log(untouched.join());
board[at] = advance();
console.log(board.join(), at);
const firstBoard = board;
board.push(replaceBoard());
console.log(firstBoard.join(), board.join());
firstBoard.push(8);
board = firstBoard;
board.length = replaceBoard() - 4;
console.log(firstBoard.join(), board.join());
totals["a"] = replaceTotals();
console.log(JSON.stringify(firstTotals), JSON.stringify(totals));
const rows = [[1], [2], [3]];
let row = 0;
rows[row]!.push((row = 1, 9));
rows[row]![0] = (row = 2, 8);
console.log(JSON.stringify(rows), row);
