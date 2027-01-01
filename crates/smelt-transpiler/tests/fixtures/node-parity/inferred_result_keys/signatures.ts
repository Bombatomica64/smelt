// A spread of a dictionary and of a list, whose keys no type says.
const counts: Record<string, number> = { x: 1, t: 5, y: 2 };
const r = [1].map((t) => ({ ...counts, t }));
console.log(
  JSON.stringify(r),
  r,
  r.map((x) => Object.keys(x).join()),
);
const list = [7, 8];
const s = [1].map((t) => ({ ...list, t }));
console.log(JSON.stringify(s));
export {};
