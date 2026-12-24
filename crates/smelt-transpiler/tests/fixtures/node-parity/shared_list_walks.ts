// A callback that writes the array it walks through the list's name at another
// element type. The walk reads each element when its turn comes, as it does
// when the callback writes through the same name.

function start(): { narrow: number[]; wide: (number | null)[] } {
  const narrow: number[] = [1, 2, 3, 4];
  const wide: (number | null)[] = narrow;
  return { narrow, wide };
}

function narrowWalks(): void {
  {
    const { narrow, wide } = start();
    console.log("map", narrow.map((x) => { wide[1] = 9; return x; }).join());
  }
  {
    const { narrow, wide } = start();
    console.log("filter", narrow.filter(() => { wide.shift(); return true; }).join(), wide.join());
  }
  {
    const { narrow, wide } = start();
    const met: number[] = [];
    narrow.forEach((x) => { wide.pop(); met.push(x); });
    console.log("forEach", met.join(), narrow.length);
  }
  {
    const { narrow, wide } = start();
    console.log("reduce", narrow.reduce((sum, x) => { wide.push(1); wide[3] = 10; return sum + x; }, 0), narrow.length);
  }
  {
    const { narrow, wide } = start();
    console.log("some", narrow.some((x) => { wide.reverse(); return x === 3; }), narrow.join());
  }
  {
    const { narrow, wide } = start();
    console.log("findIndex", narrow.findIndex((x) => { wide[2] = 7; return x === 7; }));
  }
}
narrowWalks();

function wideWalks(): void {
  {
    const { narrow, wide } = start();
    console.log("wide map", wide.map((x) => { narrow[1] = 9; return x; }).join());
  }
  {
    const { narrow, wide } = start();
    console.log("wide every", wide.every((x) => { narrow.length = 2; return x !== 3; }), wide.length);
  }
  {
    const { narrow, wide } = start();
    let turns = 0;
    const copied = Array.from(wide, (x) => { turns += 1; if (turns < 3) narrow.push(5); return x; });
    console.log("from", copied.join());
  }
}
wideWalks();

// A list only its two names share, handed to a callee that walks one while the
// callback writes the other.
function each(items: (number | null)[], run: (item: number | null) => void): void {
  items.forEach((item) => run(item));
}
function handed(): void {
  const own: number[] = [1, 2, 3];
  const seen: string[] = [];
  each(own, (item) => { own[2] = 8; own.push(0); seen.push(`${item}`); });
  console.log("handed", seen.join(), own.join());
}
handed();

// A value the walked list cannot hold matters only when the walk reaches it.
class Animal {
  name: string;
  constructor(name: string) { this.name = name; }
}
class Dog extends Animal {
  tricks = 1;
}
function foreign(): void {
  const dogs: Dog[] = [new Dog("a"), new Dog("b")];
  const animals: Animal[] = dogs;
  animals.push(new Animal("cat"));
  const names: string[] = [];
  dogs.forEach((dog) => { if (animals.length === 3) animals.pop(); names.push(dog.name); });
  console.log("left before its turn", names.join(), dogs.length);
  animals.push(new Animal("cat"));
  console.log("not reached", dogs.some((dog) => { dog.tricks += 1; animals[0] = new Dog("c"); return dog.name === "b"; }), dogs[0].name);
}
foreign();
