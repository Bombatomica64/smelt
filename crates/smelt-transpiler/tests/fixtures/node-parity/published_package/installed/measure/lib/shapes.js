const shared = { left: 1, tags: ["a"] };
export function shape() {
  return shared;
}
export class Gauge {
  #unit = "cm";
  constructor(start) {
    this.value = start;
  }
  grow(by) {
    this.value += by;
    return this;
  }
  get half() {
    return this.value / 2;
  }
  toString() {
    return this.value + this.#unit;
  }
  static of(value) {
    return new Gauge(value);
  }
}
