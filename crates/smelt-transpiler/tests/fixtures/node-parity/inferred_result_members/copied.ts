// A structured clone of an object with a getter holds the value it gives.
interface T {
  x: number;
  twice: number;
  t: number;
}
class P {
  x = 1;
  get twice(): number {
    return this.x * 2;
  }
}
const c = new P();
const o = [1].map((t): T => ({ ...c, twice: 5, t }));
console.log(JSON.stringify(o));
const g: T = {
  x: 1,
  get twice() {
    return this.x * 2;
  },
  t: 3,
};
console.log(
  JSON.stringify(g),
  JSON.stringify(structuredClone(g)),
  structuredClone(o[0]!),
);
export {};
