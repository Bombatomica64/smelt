// Unary minus and `~` on values whose type allows more than a number.

const numbers = new Set([1, 2]).values();
const first = numbers.next();
if (!first.done) console.log(-first.value, +first.value, ~first.value, first.value - 1);

const bigints = new Set([5n, 6n]).values();
const big = bigints.next();
if (!big.done) console.log(-big.value, ~big.value, big.value - 1n);

interface Row {
  n?: number;
  big?: bigint;
  either: number | string;
  nullable: number | null;
}

function fields(row: Row): void {
  if (row.n !== undefined) console.log(-row.n, -row.n * 2, 1 - -row.n, ~row.n);
  if (row.big !== undefined) console.log(-row.big, ~row.big);
  if (typeof row.either === "number") console.log(-row.either, ~row.either);
  if (row.nullable !== null) console.log(-row.nullable, ~row.nullable);
}

class Held {
  constructor(public row: Row) {}
  negated(): number {
    return this.row.n !== undefined ? -this.row.n : 0;
  }
  arrow = (): bigint => (this.row.big !== undefined ? -this.row.big : 0n);
}

function* steps(): Generator<number, string> {
  yield 3;
  yield 0;
  return "end";
}

function sum(): number {
  const running = steps();
  let total = 0;
  for (let step = running.next(); !step.done; step = running.next()) {
    total += -step.value;
  }
  return total;
}

const row: Row = { n: 4, big: 7n, either: 6, nullable: 8 };
fields(row);
const held = new Held(row);
console.log(held.negated(), held.arrow(), sum());

const lookup = new Map([["a", 2]]);
const found = lookup.get("a");
const list = [1, 2];
const record: Record<string, number> = { a: 9 };
if (found !== undefined) console.log(-found, -list[0]!, -record["a"]!, ~found, ~list[0]!);

const text = "3";
const flag = list.length > 1;
console.log(-text, -flag, -new Date(5), -"x");
console.log(~text, ~flag, ~~2.7);
