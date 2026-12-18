export class Base {
  who(): string {
    return "base";
  }
}

export class Sub extends Base {
  static n = 7;
  who(): string {
    return "sub";
  }
}

function touch(): number {
  return 1;
}

// Code runs between the classes and the constants that name them.
export const touched = touch();
export const A: Base = new Sub();
export const C: typeof Base = Sub;
