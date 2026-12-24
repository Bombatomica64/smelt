// A compound write on a place whose member another name changed after the test.
// Each function takes the object twice, so `b` can be a second name for it.
type U = number | string;
type Flag = number | string | boolean;

function field(o: { v: U }, b: { v: U }, op: string): U {
  if (typeof o.v === "number") {
    b.v = "4";
    switch (op) {
      case "+": o.v += 1; break;
      case "-": o.v -= 1; break;
      case "*": o.v *= 3; break;
      case "/": o.v /= 8; break;
      case "%": o.v %= 3; break;
      case "**": o.v **= 2; break;
      case "<<": o.v <<= 2; break;
      case ">>": o.v >>= 1; break;
      case ">>>": o.v >>>= 1; break;
      case "&": o.v &= 6; break;
      case "|": o.v |= 3; break;
      case "^": o.v ^= 5; break;
      case "++": o.v++; break;
      case "--": --o.v; break;
    }
  }
  return o.v;
}
for (const op of ["+", "-", "*", "/", "%", "**", "<<", ">>", ">>>", "&", "|", "^", "++", "--"]) {
  const same: { v: U } = { v: 1 };
  console.log(op, field(same, same, op), typeof same.v, field({ v: 9 }, { v: 1 }, op));
}

function element(a: U[], b: U[]): string {
  if (typeof a[0] === "number") {
    b[0] = "4";
    a[0] += 1;
  }
  return a.join();
}
const list: U[] = [1];
console.log(element(list, list), element([1], [1]));

function steppedElement(a: U[], b: U[]): string {
  if (typeof a[0] === "number") {
    b[0] = "4";
    a[0]++;
  }
  return JSON.stringify(a);
}
const steps: U[] = [1];
console.log(steppedElement(steps, steps), steppedElement([1], [1]));

function entry(d: Record<string, U>, b: Record<string, U>): string {
  if (typeof d["k"] === "number") {
    b["k"] = "4";
    d["k"] += 1;
  }
  return JSON.stringify(d);
}
const dict: Record<string, U> = { k: 1 };
console.log(entry(dict, dict), entry({ k: 1 }, { k: 1 }));

class Box {
  #p: U = 1;
  static s: U = 1;
  bump(b: Box): U {
    if (typeof this.#p === "number") {
      b.#p = "4";
      this.#p += 1;
    }
    return this.#p;
  }
}
const box = new Box();
console.log(box.bump(box), box.bump(new Box()));
function retext(): void {
  Box.s = "4";
}
if (typeof Box.s === "number") {
  retext();
  Box.s += 1;
}
console.log(Box.s);

// Three members, a missing one, and a list.
function flagged(o: { v: Flag }, b: { v: Flag }, next: Flag): string {
  if (typeof o.v === "number") {
    b.v = next;
    o.v += 1;
  }
  return typeof o.v + String(o.v);
}
for (const next of [true, "x", 5]) {
  const cell: { v: Flag } = { v: 1 };
  console.log(flagged(cell, cell, next));
}
function removed(o: { v?: U }, b: { v?: U }): string {
  if (typeof o.v === "number") {
    delete b.v;
    o.v += 1;
  }
  return String(o.v);
}
const gone: { v?: U } = { v: 1 };
console.log(removed(gone, gone), removed({ v: 1 }, {}));
function listed(o: { v: string | number[] }, b: { v: string | number[] }): string {
  if (typeof o.v === "string") {
    b.v = [1, 2];
    o.v += "!";
  }
  return String(o.v);
}
const texts: { v: string | number[] } = { v: "a" };
console.log(listed(texts, texts), listed({ v: "a" }, { v: "a" }));

// The object, the key and the right side run once, in order.
let count = 0;
function by(): number {
  count++;
  return 2;
}
function once(o: { v: U }[], b: { v: U }, at: () => number): U {
  if (typeof o[0]!.v === "number") {
    b.v = "4";
    o[0]!.v += by() + at();
  }
  return o[0]!.v;
}
const held: { v: U } = { v: 1 };
console.log(once([held], held, () => { count += 10; return 0; }), count);

// The value of the expression.
function shown(o: { v: U }, b: { v: U }): string {
  if (typeof o.v === "number") {
    b.v = "4";
    return String((o.v += 1));
  }
  return "no";
}
const text: { v: U } = { v: 1 };
console.log(shown(text, text), shown({ v: 1 }, { v: 1 }));
function postfix(o: { v: U }, b: { v: U }): number {
  if (typeof o.v === "number") {
    b.v = "4";
    const old: number = o.v++;
    return old * 10 + Number(o.v);
  }
  return 0;
}
const counted: { v: U } = { v: 1 };
console.log(postfix(counted, counted), postfix({ v: 1 }, { v: 1 }));

// `**=` on a plain number, and every step on a bigint member.
let plain = 3;
plain **= 2;
console.log(plain);
function big(o: { v: bigint | number }): bigint | number {
  if (typeof o.v === "bigint") {
    o.v += 2n;
    o.v++;
    o.v **= 2n;
  } else {
    o.v += 2;
    o.v++;
    o.v **= 2;
  }
  return o.v;
}
console.log(big({ v: 1n }), big({ v: 1 }));

// A right side that is a union itself, beside either member of the place.
function joined(o: { v: U }, b: { v: U }, next: U, by: U): string {
  if (typeof o.v === "string") {
    b.v = next;
    o.v += by;
  }
  return typeof o.v + " " + o.v;
}
for (const next of ["y", 4]) {
  for (const by of ["z", 5]) {
    const cell: { v: U } = { v: "x" };
    console.log(joined(cell, cell, next, by), joined({ v: "x" }, { v: "x" }, next, by));
  }
}

// An object the place holds by then becomes a primitive: by its `valueOf`, else as its text.
class Money {
  n: number;
  constructor(n: number) { this.n = n; }
  valueOf(): number { return this.n; }
}
type Tag = { k: number };
type NumberSlot = { v: number | Money };
type TextSlot = { v: string | Money };
type TagSlot = { v: string | Tag };
type CountSlot = { v: number | Tag };
function kindAndText(v: unknown): string { return typeof v + " " + String(v); }
function moneyPlus(a: NumberSlot, b: NumberSlot): string { if (typeof a.v === "number") { b.v = new Money(4); a.v += 1; } return kindAndText(a.v); }
function moneyTimes(a: NumberSlot, b: NumberSlot): string { if (typeof a.v === "number") { b.v = new Money(4); a.v *= 2; } return kindAndText(a.v); }
function moneyNext(a: NumberSlot, b: NumberSlot): string { if (typeof a.v === "number") { b.v = new Money(4); a.v++; } return kindAndText(a.v); }
function moneyJoin(a: TextSlot, b: TextSlot): string { if (typeof a.v === "string") { b.v = new Money(4); a.v += "!"; } return kindAndText(a.v); }
function tagJoin(a: TagSlot, b: TagSlot): string { if (typeof a.v === "string") { b.v = { k: 1 }; a.v += "!"; } return kindAndText(a.v); }
function tagTimes(a: CountSlot, b: CountSlot): string { if (typeof a.v === "number") { b.v = { k: 1 }; a.v *= 2; } return kindAndText(a.v); }
function joinTag(a: { v: string | number }, b: { v: string | number }, tag: string | Tag): string {
  if (typeof a.v === "string") { b.v = 4; a.v += tag; }
  return kindAndText(a.v);
}
const cash: NumberSlot = { v: 1 };
const cashAgain = cash;
console.log(moneyPlus(cash, cashAgain), moneyTimes({ v: 3 }, cash));
cash.v = 1; console.log(moneyTimes(cash, cashAgain));
cash.v = 1; console.log(moneyNext(cash, cashAgain));
const label: TextSlot = { v: "a" };
const labelAgain = label;
console.log(moneyJoin(label, labelAgain), moneyJoin({ v: "z" }, label));
const tag: TagSlot = { v: "a" };
const tagAgain = tag;
console.log(tagJoin(tag, tagAgain), tagJoin({ v: "z" }, tag));
const tally: CountSlot = { v: 1 };
const tallyAgain = tally;
console.log(tagTimes(tally, tallyAgain));
const either: { v: string | number } = { v: "a" };
const eitherAgain = either;
console.log(joinTag(either, eitherAgain, { k: 1 }));
either.v = "a"; console.log(joinTag(either, eitherAgain, "t"), joinTag({ v: "z" }, either, { k: 1 }));
