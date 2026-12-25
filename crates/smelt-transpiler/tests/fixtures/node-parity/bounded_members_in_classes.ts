// Members read through the bound of a class's own type parameter, and slots of a generic base.
export {};
{
  class Cat {
    food: string | null = null;
    tags: string[] = [];
    purr(n: number): string {
      return "purr" + n + this.food;
    }
  }
  class Tom extends Cat {
    lives = 9;
    purr(n: number): string {
      return "tom" + n;
    }
  }
  interface Named {
    name: string;
    hi(): string;
  }
  class G<T extends Cat> {
    c: T;
    constructor(c: T) {
      this.c = c;
    }
    f(): string | null {
      return this.c.food;
    }
    g(s: string): number {
      this.c.food = s;
      this.c.tags.push(s);
      return this.c.food.length;
    }
    p(): string {
      return this.c.purr(3);
    }
    all(xs: T[]): string {
      return xs.map((x) => x.purr(1) + x.tags.length).join();
    }
  }
  class H<N extends Named> {
    ns: N[] = [];
    add(n: N): this {
      this.ns.push(n);
      return this;
    }
    names(): string[] {
      return this.ns.map((n) => n.name + n.hi());
    }
    first(): N | undefined {
      return this.ns[0];
    }
  }
  const t = new Tom();
  const g = new G(t);
  console.log(g.f(), g.g("abc"), g.f(), g.c.lives, g.p(), t.food, t.tags, g.all([t, t]));
  const c = new Cat();
  console.log(new G(c).p(), new G(c).g("zz"), c.food, new G(c).p());
  const h = new H<{ name: string; hi(): string; age: number }>();
  h.add({ name: "a", hi: () => "!", age: 3 }).add({
    name: "b",
    hi() {
      return this.name;
    },
    age: 4,
  });
  console.log(h.names(), h.first()?.age);
}
{
  abstract class Repo<K, V> {
    abstract find(k: K): V | undefined;
    first(k: K): string {
      return String(this.find(k));
    }
  }
  abstract class Sure<V> extends Repo<string, V> {
    use(): V | undefined {
      return this.find("u");
    }
  }
  class Len extends Sure<number> {
    find(k: string): number {
      return k.length;
    }
  }
  const len = new Len();
  console.log(len.use(), len.first("abc"), len.find("ab"));
  const sure: Sure<number> = len;
  console.log(sure.find("four"));
  const er: any = len;
  console.log(er.first("xy"));
}
