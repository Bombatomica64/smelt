// `Object.freeze`/`seal`/`preventExtensions` set the integrity level of the
// object itself (every alias sees it), `isFrozen`/`isSealed`/`isExtensible`
// answer JavaScript's TestIntegrityLevel, and a refused property change
// throws a catchable `TypeError`, as module (strict) code does. The tests
// panicked at run time ("value is not a function") and nothing was refused.
class Point {
  constructor(public x: number, public y: number) {}
}

function tryWrite(label: string, write: () => void): void {
  try {
    write();
    console.log(label, "ok");
  } catch (e) {
    console.log(label, e instanceof TypeError);
  }
}

function main(): void {
  const frozen = Object.freeze([1, 2]);
  console.log(Object.isFrozen(frozen), frozen.length);
  const o = { a: 1, b: "x" };
  console.log(Object.isFrozen(o), Object.isSealed(o), Object.isExtensible(o));
  const alias = o;
  Object.freeze(alias);
  console.log(Object.isFrozen(o), Object.isSealed(o), Object.isExtensible(o));
  tryWrite("write frozen", () => {
    o.a = 5;
  });
  tryWrite("write erased", () => {
    (o as any).a = 6;
  });
  console.log(o.a);
  const s = Object.seal({ n: 1 });
  s.n = 2;
  console.log(s.n, Object.isSealed(s), Object.isFrozen(s), Object.isExtensible(s));
  const p = Object.preventExtensions({ q: 1 });
  console.log(Object.isExtensible(p), Object.isSealed(p));
  const arr = [3, 4];
  Object.freeze(arr);
  tryWrite("push", () => {
    arr.push(5);
  });
  tryWrite("index", () => {
    arr[0] = 9;
  });
  console.log(arr.length, arr[0]);
  const grow = [1];
  Object.seal(grow);
  grow[0] = 7;
  tryWrite("sealed push", () => {
    grow.push(2);
  });
  tryWrite("sealed pop", () => {
    grow.pop();
  });
  console.log(grow.join(","));
  const pt = new Point(1, 2);
  Object.freeze(pt);
  tryWrite("class field", () => {
    pt.x = 10;
  });
  console.log(pt.x, Object.isFrozen(pt));
  const loose = new Point(3, 4);
  loose.x = 30;
  console.log(loose.x, Object.isFrozen(loose), Object.isFrozen(5), Object.isExtensible("s"));
  console.log(Object.isFrozen(Object.preventExtensions({})), Object.isSealed(Object.preventExtensions([])), Object.isFrozen(Object.preventExtensions([])));
}

main();
export {};
