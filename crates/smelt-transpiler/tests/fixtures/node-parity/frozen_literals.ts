// Object.freeze/seal of a literal: the object used at another type is the one refused.
interface H {
  n: number;
}
interface G {
  n: number;
  tags: string[];
  inner?: H;
}
class Box {
  constructor(public g: G) {}
}
const tried = (what: string, run: () => void): void => {
  try {
    run();
    console.log(what, "no error");
  } catch (e) {
    console.log(what, e instanceof TypeError);
  }
};
const f = Object.freeze({ n: 1 }) as H;
tried("as", () => {
  f.n = 2;
});
const g: G = Object.freeze({ n: 1, tags: ["a"], inner: { n: 2 } });
tried("annotated", () => {
  g.n = 3;
});
g.tags.push("b");
if (g.inner) g.inner.n = 7;
const box = new Box(Object.seal({ n: 1, tags: [] }));
tried("sealed write", () => {
  box.g.n = 5;
});
const xs: number[] = Object.freeze([1, 2]) as number[];
tried("list", () => {
  xs.push(3);
});
function made(): H {
  return Object.freeze({ n: 9 });
}
const m = made();
tried("returned", () => {
  m.n += 1;
});
console.log(
  f.n,
  g.n,
  g.tags.join(),
  g.inner?.n,
  box.g.n,
  xs.length,
  m.n,
  Object.isFrozen(g),
  Object.isSealed(box.g),
  Object.isFrozen(f),
);
export {};
// Handed on: an argument, a list's item, a property.
const took = (h: H): boolean => Object.isFrozen(h);
const items: H[] = [Object.freeze({ n: 1 })];
const holder: { h: H } = { h: Object.freeze({ n: 1 }) };
console.log(
  took(Object.freeze({ n: 1 })),
  Object.isFrozen(items[0]),
  Object.isFrozen(holder.h),
  took({ n: 1 }),
);
