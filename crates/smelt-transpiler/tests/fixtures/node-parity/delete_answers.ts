// What `delete` does and answers for a key an object lacks, an untyped array and an untyped function.
const a: any = [1, 2, 3];
console.log(delete a[1], a[1], a.length, delete a[7], a.length);
a.label = "l";
console.log(delete a.label, a.label, Object.keys(a).includes("label"));
const t: (number | undefined)[] = [1, 2, 3];
const h: any = t;
console.log(delete h[0], t[0], t[1], h[0], t.length);
const f: any = function named() {
  return 1;
};
f.extra = 5;
console.log(f.extra, delete f.extra, f.extra, f());
const counts: Record<string, number> = { a: 1 };
console.log(delete counts.a, delete counts.a, delete counts["zz"], counts);
const map = new Map([["a", 1]]);
console.log(map.delete("a"), map.delete("a"));
const text: any = "abc";
console.log(delete text.nothing);

export {};
