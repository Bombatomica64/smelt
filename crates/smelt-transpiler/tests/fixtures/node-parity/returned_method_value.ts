// A method read as a value where the read is returned or passed, in a program
// that has no other erased value.
class Ctx {
  status = 200;
  json = (body: string): string => `${this.status}:${body}`;
  plain(body: string): string {
    return `${body}!`;
  }
}

class Sub extends Ctx {}

abstract class Shape {
  abstract area(): number;
  reader(): () => number {
    return this.area;
  }
}

class Unit extends Shape {
  area(): number {
    return 1;
  }
}

function field(): (body: string) => string {
  const c = new Ctx();
  c.status = 6;
  return c.json;
}

function method(): (body: string) => string {
  const c = new Ctx();
  return c.plain;
}

function inherited(): (body: string) => string {
  const s = new Sub();
  return s.plain;
}

function run(call: (body: string) => string): string {
  return call("run");
}

function passed(): string {
  const c = new Ctx();
  return run(c.json);
}

console.log(field()("a"), method()("b"), inherited()("c"), passed());
console.log(new Unit().reader()());
