// A class made inside a function, named like a class the module declares after it.
function returned(): any { return class Shape { sides = 1; }; }
function bound(): string {
  const Shape = class { sides = 2; twice(): number { return this.sides * 2; } };
  const one: InstanceType<typeof Shape> = new Shape();
  return `${one.twice()} ${one instanceof Shape} ${Shape.name}`;
}
function boundNamed(): any { const Shape = class Shape { sides = 3; again(): Shape { return new Shape(); } }; return new Shape().again(); }
function held(): any { return class Tool { size = 4; }; }

const inner = returned();
console.log(new inner().sides, inner.name, bound(), boundNamed().sides, new (held())().size);

class Shape { sides = 10; }
const Tool = class { size = 20; };
console.log(new Shape().sides, new Tool().size, new inner() instanceof Shape, inner === Shape, Shape.name, Tool.name);
const later = returned();
console.log(new later().sides, bound(), new Shape().sides, new (held())().size, new Tool().size);
export {};
