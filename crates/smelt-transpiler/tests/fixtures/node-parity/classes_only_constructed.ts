// A class its function only constructs and reads a static of is one struct.
function total(values: number[]) {
  class Adder {
    sum = 0;
    static zero() {
      return new Adder();
    }
    add(value: number) {
      this.sum += value;
      return this;
    }
  }
  const adder = Adder.zero();
  for (const value of values) adder.add(value);
  return new Adder().add(adder.sum).sum;
}
console.log(total([1, 2, 3]), total([4]));
