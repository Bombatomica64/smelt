// `constructor` read through a slot of the class above, where the subclass adds
// no field of its own. Only strings and booleans are printed.
export {};

class Animal {
  constructor(readonly age: number) {}
}
class Dog extends Animal {}
class Puppy extends Dog {}

function made(age: number): Animal {
  return age > 1 ? new Dog(age) : new Puppy(age);
}

const one: Animal = new Dog(3);
const several: Animal[] = [new Animal(0), new Dog(2), made(1)];

const first: string = one.constructor.name;
const second: string = made(1).constructor.name;
const names: string[] = several.map((item) => item.constructor.name);
console.log(first, second, names.join());

const isDog: boolean = one.constructor === Dog;
const isAnimal: boolean = one.constructor === Animal;
console.log(isDog, isAnimal);
