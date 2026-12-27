console.log(["1", "2", "3"].map(parseInt as any));
function each(f: (a: number, b?: number, c?: number) => void) {
  f(1);
  f(1, undefined);
  f(1, 2, 3);
}
each((...r) => console.log(r.length, r));
each((a, b = 9, c = b) => console.log(a, b, c));
each((a) => console.log(a));
[1].forEach((...r: any[]) => console.log(r.length));
[3, 4].reduce((...r: any[]) => {
  console.log(r.length);
  return 0;
});
const m = new Map([["a", 1]]);
m.forEach((...r) => console.log(r.length));
Promise.resolve(5).then((...r) => console.log("then", r.length));
setTimeout((...r: any[]) => console.log("t", r.length, r), 0, 1, undefined);
export {};
