// A record field a callee merged a value of another type into holds both
// types, while TypeScript still declares the field's own: each read below is
// typed `string`, and the value is a number.
//
// `.length` on a value whose arm has no `length` answers `undefined`, as in
// JavaScript, and an arm that has one (a string, a list, a record field named
// `length`) answers its own. A string method on the number arm throws a
// catchable `TypeError` wherever the call is: a plain function, a closure, a
// getter, an async function (a rejected promise), and `finally` still runs.

function report(where: string, error: unknown): void {
  console.log(where, error instanceof TypeError, (error as Error).name);
}

const target = { label: "x", n: 1 };
Object.assign(target, { label: 5 });

function upper(): string {
  return target.label.toUpperCase();
}

class Holder {
  get shout(): string {
    return target.label.toUpperCase();
  }
}

async function upperLater(): Promise<string> {
  return target.label.toUpperCase();
}

function lengthOf(value: string | number[] | { length: number }): number {
  return value.length;
}

async function run(): Promise<void> {
  console.log(target.label.length);
  const text = { v: "abc" };
  Object.assign(text, { v: { length: 9 } });
  console.log(text.v.length);
  const list = { v: "abc" };
  Object.assign(list, { v: [1, 2, 3, 4] });
  console.log(list.v.length);
  console.log(lengthOf("abcd"), lengthOf([1, 2]), lengthOf({ length: 7 }));

  try {
    console.log(target.label.toUpperCase());
  } catch (error) {
    report("in try", error);
  }
  try {
    console.log((target.label as string).toUpperCase());
  } catch (error) {
    report("asserted", error);
  }
  try {
    console.log(upper());
  } catch (error) {
    report("function", error);
  }
  const closure = () => target.label.toUpperCase();
  try {
    console.log(closure());
  } catch (error) {
    report("closure", error);
  }
  try {
    console.log(new Holder().shout);
  } catch (error) {
    report("getter", error);
  }
  try {
    console.log(await upperLater());
  } catch (error) {
    report("async", error);
  }
  let cleaned = false;
  try {
    try {
      console.log(upper());
    } finally {
      cleaned = true;
    }
  } catch (error) {
    report("finally", error);
  }
  console.log("finally ran", cleaned);
  // The record is not left borrowed by the throw: it is written and read again.
  target.label = "y";
  target.n = target.n + 1;
  console.log(target.label, target.n);
}
run().then(() => console.log("done"));
