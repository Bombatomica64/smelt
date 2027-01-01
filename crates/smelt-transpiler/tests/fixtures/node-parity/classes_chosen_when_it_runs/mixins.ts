export type Maker = new (...args: any[]) => { show(): string };

export function Loud<T extends Maker>(
  Base: T,
  { mark = "!" }: { mark?: string } = {},
  ...more: string[]
) {
  class Louder extends Base {
    static loud = true;
    show() {
      return super.show().toUpperCase() + mark + more.join("-");
    }
  }
  return Louder;
}

// Gives the class it is given to another such function.
export const Twice = <T extends Maker>(Base: T, times = 2) => {
  const Inner = Loud(Base, { mark: "?" });
  return class extends Inner {
    show() {
      return super.show().repeat(times);
    }
  };
};

// Makes no class where it is given none.
export function maybe<T extends Maker>(Base?: T): any {
  if (!Base) return "none";
  return class Some extends Base {
    some = true;
  };
}
