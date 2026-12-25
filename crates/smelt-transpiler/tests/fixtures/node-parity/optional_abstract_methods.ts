// `?.` on a method that the class of the receiver leaves abstract.
abstract class Shape {
  abstract area(k: number): number;
  abstract label(): string | undefined;
  abstract boom(): number;
  sides(): number {
    return 0;
  }
}
class Sq extends Shape {
  s: number;
  constructor(s: number) {
    super();
    this.s = s;
  }
  area(k: number): number {
    this.s += 1;
    return this.s * k;
  }
  label(): string | undefined {
    return this.s > 3 ? "big" : undefined;
  }
  boom(): number {
    throw new Error("boom " + this.s);
  }
  sides(): number {
    return 4;
  }
}
abstract class Named extends Shape {
  abstract title(): string;
  label(): string {
    return "named " + this.title();
  }
}
class Tri extends Named {
  area(k: number): number {
    return k;
  }
  title(): string {
    return "tri";
  }
  boom(): number {
    return 3;
  }
}
const pick = (n: number): Shape | null => (n === 0 ? null : n === 1 ? new Sq(2) : new Tri());
const named = (n: number): Named | undefined => (n > 0 ? new Tri() : undefined);
for (const n of [0, 1, 2]) {
  const s = pick(n);
  console.log(s?.area(2), s?.area(2), s?.label(), s?.sides(), s?.label()?.length);
  try {
    console.log(s?.boom());
  } catch (e) {
    console.log((e as Error).message);
  }
}
console.log(named(0)?.title(), named(1)?.title(), named(1)?.area(5), named(1)?.label());
abstract class Node1 {
  abstract twin(): Node1;
  abstract id(): string;
}
abstract class Leafy extends Node1 {
  abstract twin(): Leafy;
  abstract leaves(): number;
}
class Fern extends Leafy {
  n: number;
  constructor(n: number) {
    super();
    this.n = n;
  }
  twin(): Fern {
    return new Fern(this.n + 1);
  }
  id(): string {
    return "fern" + this.n;
  }
  leaves(): number {
    return this.n * 2;
  }
}
const leafy = (n: number): Leafy | null => (n > 0 ? new Fern(n) : null);
const held = leafy(3);
console.log(leafy(1)?.twin().leaves(), leafy(0)?.twin().leaves(), held?.twin()?.twin().id(), held?.id());
