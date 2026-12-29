// Printed through the view, the object is the class it was built as.
export {};
class Animal { constructor(public age: number) {} }
class Dog extends Animal {}
class Kennel { constructor(public dog: Dog) {} }
interface HasAnimal { dog: Animal }
function three(v: HasAnimal): void { console.log("3", v); }

const c = new Kennel(new Dog(3));
three(c);
