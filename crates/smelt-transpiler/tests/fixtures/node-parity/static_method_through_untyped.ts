// Static methods called by name, and through a class reached from an untyped instance.

class Tools {
  static total(xs: number[], label: string): string {
    let n = 0;
    for (const x of xs) n += x;
    return label + n;
  }

  static fill(out: (number | string)[], names: string[], tag: string): number {
    for (const name of names) out.push(name + tag);
    return out.length;
  }

  static count(first: string[], ...rest: string[]): number {
    return first.length + rest.length;
  }

  size: number;

  constructor(size: number) {
    this.size = size;
  }
}

class Base {
  static kept: string[] = ["a"];

  static get names(): string[] {
    return Base.kept;
  }

  static set names(value: string[]) {
    Base.kept = value;
  }

  static join(parts: string[], separator: string): string {
    return parts.join(separator);
  }
}

class Sub extends Base {}

function classOf(instance: any): any {
  return instance.constructor;
}

const numbers = [1, 2, 3];
const label = "sum ";
console.log(Tools.total(numbers, label), Tools.total(numbers, label), label);

const wide: (number | string)[] = [5];
const names = ["x", "y"];
const tag = "!";
console.log(Tools.fill(wide, names, tag), wide, names, tag);
console.log(Tools.count(names, "z"), names);

const erased = classOf(new Tools(2));
console.log(erased.total(numbers, "untyped "), numbers);
console.log(erased.fill(wide, names, "?"), wide, names);
console.log(erased.count(names, "p", "q"), names);

const mine = ["p", "q"];
Sub.names = mine;
mine.push("r");
console.log(Base.names, Sub.names, Sub.join(mine, "-"), mine);
