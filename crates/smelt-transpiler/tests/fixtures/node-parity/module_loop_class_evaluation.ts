const made: number[] = [];
for (const i of [1, 2, 3]) { const K = class { static n = i * 10; static inc(): number { return ++K.n; } }; made.push(K.inc()); }
console.log(made.join(","));
const viaFor: number[] = [];
for (let j = 0; j < 3; j++) {
  class Counter { static count = j; static bump(): number { Counter.count += 100; return Counter.count; } }
  Counter.bump();
  viaFor.push(Counter.bump());
}
console.log(viaFor.join(","));
const viaWhile: string[] = [];
let w = 0;
while (w < 2) {
  const seen = w * 3;
  class Tag { static label = "w" + w; read(): string { return Tag.label + ":" + seen; } }
  viaWhile.push(new Tag().read());
  w++;
}
console.log(viaWhile.join(","));
const readers: Array<() => number> = [];
for (const k of [5, 6]) {
  class Reader { static base = k; get(): number { return Reader.base + k; } }
  const r = new Reader();
  readers.push(() => r.get());
}
console.log(readers.map((f) => f()).join(","));
const statics: Array<() => number> = [];
for (const m of [7, 8]) {
  class Holder { static n = m; static bump(): number { return ++Holder.n; } }
  statics.push(() => Holder.bump());
}
console.log(statics.map((f) => f()).join(","), statics.map((f) => f()).join(","));
class Once { static hits = 0; static hit(): number { return ++Once.hits; } }
for (let q = 0; q < 3; q++) Once.hit();
console.log(Once.hits);
for (const z of [1, 2]) {
  class Plain { value(): number { return z * 2; } }
  console.log(new Plain().value());
}
let d = 0;
do {
  class Step { static at = d; static next(): number { return Step.at + 10; } }
  console.log(Step.next());
  d++;
} while (d < 2);
for (const key in { a: 1, b: 2 }) {
  class Named { static key = key; describe(): string { return Named.key + "/" + key; } }
  console.log(new Named().describe());
}
