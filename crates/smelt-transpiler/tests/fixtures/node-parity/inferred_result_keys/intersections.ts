// A spread of an intersection, whose keys the checker lists last.
interface A {
  a: number;
}
interface B {
  b: string;
}
type AB = A & B;
interface Opt {
  o?: string;
}
const ab: AB = { a: 1, b: "b" };
const made = [1, 2].map((t) => ({ ...ab, t }));
console.log(
  made,
  JSON.stringify(made),
  made.map((m) => Object.keys(m).join()),
);
const last = [1].map((t) => ({ t, ...ab }));
console.log(JSON.stringify(last), last);
const again = [1].map((n) => ({ ...ab, b: "set", a: n }));
console.log(JSON.stringify(again));
const ao: A & Opt & B = { a: 1, b: "b" };
const late = [1].map(() => ({ ...ao, o: "set" }));
console.log(JSON.stringify(late), late);
const un: (A & B) | undefined = [1].length > 0 ? ab : undefined;
const maybe = [1].map((t) => ({ ...un, t }));
console.log(JSON.stringify(maybe));
export {};
