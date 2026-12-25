// A closure replaces a list by an object with its own `valueOf`, after the test.
class Money {
  amount: number;
  constructor(amount: number) {
    this.amount = amount;
  }
  valueOf(): number {
    return this.amount;
  }
}
function own(box: { held: Money | string[] }): string {
  const replace = (): void => {
    box.held = new Money(4);
  };
  if (Array.isArray(box.held)) {
    replace();
    console.log(box.held.valueOf());
    return "list";
  }
  return "money";
}
try {
  console.log(own({ held: ["a"] }));
} catch (error) {
  console.log(error instanceof TypeError);
}
