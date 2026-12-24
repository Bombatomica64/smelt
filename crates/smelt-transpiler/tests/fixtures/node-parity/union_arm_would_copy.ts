// The slot's arm declares an optional property the object's type does not, and an
// object of that type comes from `JSON.parse`, so it may have the property at any
// type: it could only enter as a copy.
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
const parsed = (text: string): S1 => JSON.parse(text);
run(parsed('{"k":"s","w":"a"}'));
