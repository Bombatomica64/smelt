export {};
interface Count { n: number }
interface Loose { n: number | string }
interface Some { n?: number }
class Held { static n = 1; }
const count: Count = Held;
const loose: Loose = count;
loose.n = 2;
console.log(Held.n, count.n, loose.n);
try {
  loose.n = "three";
  console.log("kept");
} catch (error) {
  console.log("refused", error instanceof TypeError);
}
console.log(loose.n);
Held.n = 4;
const some: Some = count;
try {
  delete some.n;
  console.log("deleted");
} catch (error) {
  console.log("refused", error instanceof TypeError);
}
console.log(some.n);
