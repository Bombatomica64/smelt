// The class an instance was constructed as, printed through a slot of the class
// above it, where the subclass adds no field of its own.
export {};

class Animal {
  constructor(readonly age: number) {}
}
class Dog extends Animal {}
class Puppy extends Dog {}

class Pen<T> {
  constructor(readonly inside: T) {}
}

function made(age: number): Animal {
  return age > 1 ? new Dog(age) : new Puppy(age);
}
function show<T>(value: T): void {
  console.log(value);
}

const one: Animal = new Dog(3);
const several: Animal[] = [new Animal(0), new Dog(2), made(1)];
const byName = new Map<string, Animal>([["rex", made(5)]]);
const maybe: Animal | undefined = several.at(1);

console.log(one);
console.log(several);
console.log({ held: one, pen: new Pen<Animal>(made(1)) });
console.log(byName, maybe);
show(one);
show(several);

const hidden: unknown = one;
console.log(hidden);

console.log(String(one), JSON.stringify(several), Object.keys(one));
