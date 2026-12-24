// Reads that meet a value the list's element type cannot hold.
import type { int32 } from "bun";
class Animal {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}
class Dog extends Animal {
  tricks = 1;
}
interface Named {
  a: number;
}
interface Wide {
  a: number;
  b?: number;
}
interface Cursor {
  column: int32;
}
interface Loose {
  column: number;
}
function add(xs: Animal[]): void {
  xs.push(new Animal("cat"));
}
function dogs(): Dog[] {
  const made: Dog[] = [new Dog("a")];
  add(made);
  return made;
}
function report(name: string, body: () => string): void {
  try {
    console.log(name, body());
  } catch (error) {
    console.log(name, error instanceof TypeError, (error as Error).message);
  }
}
report("length", () => `${dogs().length}`);
report("other element", () => dogs()[0].name);
report("element", () => dogs()[1].name);
report("walk", () => dogs().map((dog) => dog.name).join());
report("pop", () => `${dogs().pop()?.name}`);
report("interface", () => {
  const rows: Wide[] = [{ a: 1 }];
  const narrow: Named[] = rows;
  narrow.push({ a: 2 });
  return `${narrow.length} ${rows.length} ${rows[1].a}`;
});
report("closure", () => {
  const own: Dog[] = [];
  const animals: Animal[] = own;
  const later = (): void => {
    animals.push(new Animal("cat"));
  };
  later();
  return `${own.length} ${own[0].name}`;
});
report("narrower number", () => {
  const cursors: Cursor[] = [{ column: 1 }];
  const loose: Loose[] = cursors;
  loose[0] = { column: 1.5 };
  return `${loose[0].column} ${cursors[0].column}`;
});

// In the `try` the read stands in. What `pop` took out has left the list, so
// the loop ends.
function drain(): void {
  const own = dogs();
  own.push(new Dog("b"));
  const seen: string[] = [];
  while (own.length > 0) {
    try {
      const last = own.pop();
      if (last !== undefined) seen.push(last.name);
    } catch {
      seen.push("caught");
    }
  }
  console.log("drain", seen.join());
}
drain();
