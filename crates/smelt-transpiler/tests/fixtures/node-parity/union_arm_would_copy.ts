// The slot's arm declares an optional property the object's type does not, and an
// object of that type was built with the property at another type, so it enters as
// a copy.
interface Own { k: "s"; w: string; extra: string }
interface S1 { k: "s"; w: string }
interface S2 { k: "s"; w: string; extra?: number }
interface N { k: "n"; v: number }
const touch = (b: N | S2): void => {
  if (b.k === "s") {
    b.w = `${b.w}!`;
    b.extra = 4;
  }
};
const run = (x: N | S1): void => {
  try {
    touch(x);
    console.log(JSON.stringify(x));
  } catch (error) {
    console.log((error as Error).name, (error as Error).message);
  }
};
run({ k: "n", v: 1 });
const hide = (own: Own): S1 => own;
run(hide({ k: "s", w: "a", extra: "x" }));
