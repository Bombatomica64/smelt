// A printed instance shows the fields of the subclass stored in the slot, and
// those hold instances at their own base. No value here is `unknown` or typed
// by a parameter: such a print may show any class.
export {};

class Guest {
  constructor(readonly nights: number) {}
}
class Regular extends Guest {}

class Place {
  constructor(readonly size: number) {}
}
class Kennel extends Place {
  constructor(size: number, readonly guest: Guest) {
    super(size);
  }
}

const place: Place = new Kennel(1, new Regular(2));
console.log(place);

// Stored at the class above in two steps.
class Lid {
  constructor(readonly width: number) {}
}
class Hinged extends Lid {}

class Toy {
  constructor(readonly price: number) {}
}
class Box extends Toy {}
class Crate extends Box {
  constructor(price: number, readonly lid: Lid) {
    super(price);
  }
}

const box: Box = new Crate(3, new Hinged(4));
const toys: Toy[] = [box, new Toy(5)];
console.log(toys);

// Printed through an interface, which a class with such a field conforms to.
class Animal {
  constructor(readonly age: number) {}
}
class Dog extends Animal {}

class Coat {
  constructor(readonly length: number) {}
}
class Curly extends Coat {}
class Sheep {
  constructor(readonly age: number, readonly coat: Coat) {}
}

interface HasAge {
  readonly age: number;
}

function showAge(value: HasAge): void {
  console.log(value);
}

const animal: Animal = new Dog(6);
showAge(new Dog(7));
showAge(animal);
showAge(new Sheep(8, new Curly(9)));
