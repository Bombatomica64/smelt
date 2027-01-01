// A subclass's method answers where the base's is `void`: abstract, async, inherited,
// read as a value and called through `?.`.
abstract class Gauge { abstract read(x: number): void; poll(): void { this.read(1); } }
abstract class Scaled extends Gauge {
  abstract read(x: number): number;
  twice(): number { return this.read(1) + this.read(2); }
}
class Tens extends Scaled { read(x: number): number { return x * 10; } }
class More extends Tens { read(x: number): number { return super.read(x) + 1; } }
const gauges: Scaled[] = [new Tens(), new More()];
for (const gauge of gauges) { gauge.poll(); console.log(gauge.read(3), gauge.twice()); }
const tens: Tens = new More();
console.log(tens.read(4));

class Step { run(x: number): void { console.log("step", x); } go(): void { this.run(1); } }
class Plus extends Step {
  n = 3;
  run(x: number): number { if (x > 5) throw new Error("big"); return x + this.n; }
}
class Late extends Plus { sum(): number { return this.run(1) + this.run(2); } }
const plus = new Plus();
const taken: (x: number) => number = plus.run.bind(plus);
console.log(taken(1), [1, 2].map((x) => plus.run(x)), new Late().sum());
try { plus.run(9); } catch (error) { console.log((error as Error).message); }
const maybe: Late | undefined = gauges.length > 1 ? new Late() : undefined;
console.log(maybe?.run(2));

class Later extends Step { async run(x: number): Promise<number> { return x * 2; } }
class Done extends Step { async run(x: number): Promise<void> { console.log("done", x); } }
async function main(): Promise<void> {
  console.log(await new Later().run(4));
  await new Done().run(5);
  new Done().go();
}
main();
