// Reads that meet a value the list's element type cannot hold.
class Animal {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}
class Dog extends Animal {
  tricks = 1;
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
report("closure", () => {
  const own: Dog[] = [];
  const animals: Animal[] = own;
  const later = (): void => {
    animals.push(new Animal("cat"));
  };
  later();
  return `${own.length} ${own[0].name}`;
});
// The values before the foreign one are handed over first, and what a `splice`
// took out has left the list.
report("reached", () => {
  const met: string[] = [];
  try {
    dogs().forEach((dog) => met.push(dog.name));
  } catch {
    met.push("caught");
  }
  return met.join();
});
report("splice", () => {
  const own = dogs();
  try {
    return `${own.splice(1, 1).length}`;
  } catch {
    return `caught ${own.length}`;
  }
});
report("find", () => {
  try {
    return `${dogs().find((dog) => dog.name === "cat")?.name}`;
  } catch {
    return "caught";
  }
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
