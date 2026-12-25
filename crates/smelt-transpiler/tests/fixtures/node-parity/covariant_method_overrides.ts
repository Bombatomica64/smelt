// Overrides that narrow what a method returns, called through the base, the subclass and `any`.
{
  abstract class Part {
    abstract area(): number;
    abstract copy(): Part;
    bigger(): Part {
      return this.copy();
    }
  }
  class Disc extends Part {
    r: number;
    constructor(r: number) {
      super();
      this.r = r;
    }
    area(): number {
      return this.r * 3;
    }
    copy(): Disc {
      return new Disc(this.r + 1);
    }
  }
  class Ring extends Disc {
    copy(): Ring {
      return new Ring(this.r * 10);
    }
  }
  const d: Part = new Disc(2);
  const r: Part = new Ring(2);
  console.log(d.copy().area(), d.bigger().area(), r.copy().area(), r.bigger().area(), new Ring(1).copy().r);
}

{
  abstract class Part {
    abstract area(): number;
    abstract copy(): Part;
    bigger(): Part {
      return this.copy();
    }
    maybe(n: number): Part | null {
      return n > 0 ? this : null;
    }
  }
  class Disc extends Part {
    r: number;
    constructor(r: number) {
      super();
      this.r = r;
    }
    area(): number {
      return this.r * 3;
    }
    copy(): Disc {
      return new Disc(this.r + 1);
    }
    maybe(n: number): Disc {
      return new Disc(n);
    }
  }
  class Ring extends Disc {
    copy(): Ring {
      return new Ring(this.r * 10);
    }
  }
  class Plain extends Part {
    area(): number {
      return 1;
    }
    copy(): Part {
      return this;
    }
  }
  const all: Part[] = [new Disc(2), new Ring(2), new Plain()];
  for (const p of all)
    console.log(
      p.copy().area(),
      p.bigger().area(),
      p.maybe(0)?.area(),
      p.maybe(4)?.area(),
      p.copy() instanceof Disc,
      p.copy() === p,
    );
  console.log(new Ring(1).copy().r, new Disc(1).copy().copy().r);
  const erased: any = new Ring(3);
  console.log(erased.copy().r, erased.bigger().area());
  class Chain {
    n = 0;
    add(x: number): Chain {
      this.n += x;
      return this;
    }
  }
  class Sub extends Chain {
    add(x: number): Sub {
      super.add(x * 2);
      return this;
    }
    end(): string {
      return "n" + this.n;
    }
  }
  const c: Chain = new Sub();
  console.log(c.add(1).add(2).n, new Sub().add(4).add(1).end());
}
