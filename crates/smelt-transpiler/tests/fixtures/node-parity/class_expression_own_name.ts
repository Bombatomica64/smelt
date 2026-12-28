// `const Bound = class Own {…}` in a function: code calls the class `Bound`, its own body
// calls it `Own`, and JavaScript names it `Own`.
function counter(): any {
  const Bound = class Own {
    static made = 0;
    constructor() {
      Own.made += 1;
    }
    self(): any {
      return Own;
    }
    static again(): Own {
      return new Own();
    }
  };
  new Bound();
  Bound.again();
  return Bound;
}
function other(): any {
  // The same binding in another function is another class.
  const Bound = class Different {
    static made = 10;
  };
  return Bound;
}
class Bound {
  static made = 100;
}
const first: any = counter();
const second: any = other();
console.log(first.name, first.made, new first().self() === first, first.made);
console.log(second.name, second.made, (Bound as any).name, Bound.made);

function perCall(start: number): any {
  const Counted = class Inner {
    static at = start;
    where(): number {
      return Inner.at;
    }
    self(): any {
      return Inner;
    }
  };
  return Counted;
}
const one: any = perCall(1);
const two: any = perCall(2);
console.log(one.name, new one().where(), new two().where(), new one().self() === one, new one().self() === two);

function shadowed(): string {
  const Outer = class Own {
    label(): string {
      const Outer = "a local of the method";
      return `${Outer}, ${Own.name}`;
    }
  };
  return new Outer().label();
}
console.log(shadowed());
{
  const InBlock = class Named {
    value = 4;
  };
  const made = new InBlock();
  console.log(made, made instanceof InBlock, InBlock.name);
}

// A class in a function is itself inside its bodies, whatever class has the name around it.
class Shared {
  static made = 9;
  value = 1;
  self(): any {
    return Shared;
  }
  inner(): any {
    class Shared {
      value = 2;
      self(): any {
        return Shared;
      }
      again(): Shared {
        return new Shared();
      }
    }
    const held = new Shared();
    return [held.self() === Shared, held.again().value, held instanceof Shared];
  }
}
const expression = (): any =>
  class Shared {
    value = 3;
    self(): any {
      return Shared;
    }
    again(): any {
      return new Shared();
    }
  };
const Made: any = expression();
const held: any = new Made();
console.log(held.self() === Made, held.self() === (Shared as any), held.again().value, Made.name);
console.log(new Shared().inner(), new Shared().self() === Shared, new Shared().value, Shared.made);
export {};
