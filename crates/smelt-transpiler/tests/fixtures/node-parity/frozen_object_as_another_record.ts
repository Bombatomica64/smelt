// An object frozen before it is read as another record type refuses a write
// through that type too.
function frozen(): void {
  interface Bare { a: number }
  const o: any = Object.freeze({ a: 1 });
  const s: Bare = o;
  try {
    s.a = 2;
    console.log("no throw");
  } catch (e) {
    console.log("frozen", e instanceof TypeError);
  }
  console.log(s.a, o.a, Object.isFrozen(s));
}

function sealed(): void {
  interface Loose { a: number; b?: number }
  const o: any = Object.seal({ a: 1, b: 2 });
  const s: Loose = o;
  s.a = 2;
  try {
    delete s.b;
    console.log("no throw");
  } catch (e) {
    console.log("sealed", e instanceof TypeError);
  }
  console.log(s.a, s.b, Object.isSealed(s));
}

frozen();
sealed();

export {};
