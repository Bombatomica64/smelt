// A write through a type assertion writes the place itself.
interface Slot { v?: number; w: number | string; next?: Slot }
const a: number[] = [1];
a[0]! += 1;
console.log(a[0]);
a[0]! = 5;
console.log(a[0]!++, --a[0]!, a[0]);

const o: Slot = { v: 2, w: 3 };
o.v! += 1;
o.v!++;
o.v! *= 2;
console.log(o.v, (o.v! -= 1));
(o.w as number) = 7;
(o.w as number) += 1;
(o.w satisfies number | string as number)++;
console.log(o.w);
const gap: Slot = { w: 0 };
gap.v! += 1;
console.log(gap.v);

const totals: Record<string, number | undefined> = { a: 1 };
totals["a"]! += 4;
totals["b"]! ??= 9;
console.log(totals["a"], totals["b"]);

let n: number | undefined = 1;
n! += 1;
(n as number) = n! + 1;
console.log(n);

let index = 0;
function next(): number { index += 1; return index - 1; }
const list: number[] = [10, 20];
list[next()]! += 1;
console.log(list.join(), index);

class Counter {
  #n?: number = 1;
  static total?: number = 3;
  bump(): number { this.#n!++; this.#n! += 2; return this.#n!; }
}
Counter.total! += 1;
console.log(new Counter().bump(), Counter.total);

[a[0]!, (o.w as number)] = [8, 9];
({ v: o.v! } = { v: 11 });
for (a[0]! of [6, 7]) { console.log(a[0]); }
console.log(a[0], o.w, o.v);
