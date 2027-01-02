// `key in object` evaluates the key before the object, whichever of them runs code.
const log: string[] = [];
function key(name: string): string {
  log.push("key");
  return name;
}
function made(): Record<string, number> {
  log.push("object");
  return { a: 1 };
}
function told(): string {
  return log.splice(0).join();
}
console.log(key("a") in made(), told());
console.log(!(key("b") in made()), told());

function readsBeforeTheGetter(): void {
  let name = "a";
  const held = {
    get items(): Record<string, number> {
      name = "z";
      return { a: 1 };
    },
  };
  console.log(name in held.items, name);
}
readsBeforeTheGetter();

function readsTheObjectAfterTheKey(): void {
  let items: Record<string, number> = { a: 1 };
  const changed = (): string => {
    items = { b: 2 };
    return "b";
  };
  console.log(changed() in items);
}
readsTheObjectAfterTheKey();

// `Reflect.has` takes the object first.
console.log(Reflect.has(made(), key("a")), told());

class Left {}
class Right {}
function instance(): Left | Right {
  log.push("value");
  return new Left();
}
function asked(): typeof Left {
  log.push("class");
  return Left;
}
console.log(instance() instanceof asked(), told());

// What answers without the object still evaluates it.
function* numbers(): Generator<number> {
  yield 1;
}
const walk = numbers();
console.log("done" in walk.next(), walk.next().done);
export {};
