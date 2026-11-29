// A class reads and writes its own `static #private` fields and calls its
// `static #private` methods through the class name and through `this` in a
// static method, as it does its public statics. `C.#count` was refused
// ("unresolved identifier C").
class Counter {
  static #count = 0;
  static #history: string[] = [];
  static #label(n: number): string {
    return `n=${n}`;
  }
  static make(): number {
    Counter.#count += 1;
    Counter.#count++;
    Counter.#history.push(Counter.#label(Counter.#count));
    return Counter.#count;
  }
  static reset(): void {
    this.#count = 0;
  }
  static read(): string {
    return Counter.#history.join(",") + " / " + this.#count;
  }
}
function main(): void {
  Counter.make();
  Counter.make();
  console.log(Counter.read());
  Counter.reset();
  console.log(Counter.read(), Counter.make());
}

main();
