// A method called through a slot that declares other parameters, or another promise.
{
  abstract class Log {
    abstract write(line: string): string;
    abstract many(...xs: number[]): number;
    abstract all(a: number, ...xs: number[]): number;
  }
  class L extends Log {
    write(line: string, level?: number, tag = "dflt"): string {
      return `${line}/${level}/${tag}`;
    }
    many(a: number, b: number): number {
      return a + b;
    }
    all(...xs: number[]): number {
      return xs.length * 100 + xs[0];
    }
  }
  class Extra extends Log {
    write(line: string, ...more: string[]): string {
      return line + more.length;
    }
    many(): number {
      return 0;
    }
    all(a: number): number {
      return a;
    }
  }
  const logs: Log[] = [new L(), new Extra()];
  for (const g of logs) console.log(g.write("a"), g.many(1, 2, 3), g.all(5, 6, 7), g.all(1));
  const shape: { write(line: string): string } = new L();
  console.log(shape.write("s"));
  const sum: { many(...xs: number[]): number } = new Extra();
  console.log(sum.many(9));
}

{
  class R {
    async go(n: number): Promise<number> {
      if (n > 1) throw new Error("go" + n);
      return n;
    }
    async none(): Promise<void> {}
    async name(): Promise<string> {
      return "r";
    }
  }
  class Q extends R {
    async go(n: number): Promise<number> {
      return (await super.go(n)) + 10;
    }
  }
  type Wide = {
    go(n: number): Promise<number | null>;
    none(): Promise<void>;
    name(): Promise<string | undefined>;
  };
  const all: Wide[] = [new R(), new Q()];
  const main = async (): Promise<void> => {
    for (const o of all) {
      console.log(await o.go(1), await o.none(), await o.name());
      try {
        await o.go(2);
      } catch (e) {
        console.log((e as Error).message);
      }
    }
  };
  void main();
}
