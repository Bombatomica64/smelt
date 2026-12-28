export {};
class Animal {
  #id = 1;
  #n = 0;
  static #made = 0;
  static made(): number {
    return ++Animal.#made;
  }
  id(): number {
    this.#n++;
    return this.#id + this.#n;
  }
  #tag(): string {
    return "animal";
  }
  tag(): string {
    return this.#tag();
  }
  get #size(): number {
    return 1;
  }
  size(): number {
    return this.#size;
  }
}
class Dog extends Animal {
  #id = "two";
  #n = 10;
  static #made = "d";
  static dogs(): string {
    Dog.#made += "!";
    return Dog.#made;
  }
  own(): string {
    this.#n += 5;
    return this.#id + this.#n;
  }
  #tag(): number {
    return 7;
  }
  dogTag(): number {
    return this.#tag() + 1;
  }
  get #size(): string {
    return "big";
  }
  dogSize(): string {
    return this.#size;
  }
  names(): string {
    return this.#tag.name;
  }
}
class Puppy extends Dog {
  #id = [3];
  age(): number[] {
    this.#id.push(4);
    return this.#id;
  }
}
class Outer {
  #id = "outer";
  make(): string {
    class Inner extends Animal {
      #id = true;
      read(outer: Outer): string {
        return `${this.#id} ${this.id()}`;
      }
    }
    return `${new Inner().read(this)} ${this.#id}`;
  }
}
const dog = new Dog();
console.log(dog.id(), dog.own(), dog.id(), dog.own(), dog);
console.log(dog.tag(), dog.dogTag(), dog.size(), dog.dogSize());
console.log(Animal.made(), Animal.made(), Dog.dogs(), Dog.made());
const puppy = new Puppy();
console.log(puppy.id(), puppy.own(), puppy.age(), Object.keys(puppy), JSON.stringify(puppy));
console.log(new Outer().make());
const animal: Animal = puppy;
console.log(animal.id(), animal.tag());
const erased: any = dog;
console.log(Object.keys(erased), erased.own(), erased.id());
console.log(dog.names());
