// Methods of an object literal that read their own `this` are bound to the
// record the literal builds (decision A1, docs/design/decisions-2026-11.md):
// `this` is that record, typed, through every call of the method.

// An unannotated literal: the record the checker infers.
const counter = {
  n: 0,
  step: 2,
  inc() {
    this.n += this.step;
    return this.n;
  },
  twice() {
    return this.inc() + this.inc();
  },
  later() {
    // An arrow inside the method sees the method's `this`.
    return () => this.n * 10;
  },
};
counter.inc();
const read = counter.later();
console.log(counter.twice(), counter.n, read());
counter.step = 5;
console.log(counter.inc(), read());

// Through an interface slot: a factory, a parameter, two independent objects.
interface Account {
  owner: string;
  balance: number;
  deposit(amount: number): number;
  describe(): string;
}
function open(owner: string): Account {
  return {
    owner,
    balance: 0,
    deposit(amount: number) {
      this.balance += amount;
      return this.balance;
    },
    describe() {
      return `${this.owner}:${this.balance}`;
    },
  };
}
function payAll(accounts: Account[], amount: number): void {
  for (const account of accounts) account.deposit(amount);
}
const alice = open("alice");
const bob = open("bob");
alice.deposit(10);
payAll([alice, bob], 5);
console.log(alice.describe(), bob.describe(), alice.balance + bob.balance);

// A literal handed straight to an interface parameter.
function run(account: Account): string {
  account.deposit(1);
  return account.describe();
}
console.log(
  run({
    owner: "carol",
    balance: 100,
    deposit(amount: number) {
      this.balance -= amount;
      return this.balance;
    },
    describe() {
      return this.owner + "=" + this.balance;
    },
  }),
);

// An array of literals: each method sees its own element.
const lights = [
  { name: "red", on: false, toggle() { this.on = !this.on; return this.on; } },
  { name: "green", on: true, toggle() { this.on = !this.on; return this.on; } },
];
for (const light of lights) light.toggle();
lights[0].toggle();
console.log(lights.map((light) => `${light.name}=${light.on}`).join(","));

// A nested literal: `this` is the inner object.
const machine = {
  label: "m",
  gauge: {
    level: 1,
    raise(by: number) {
      this.level += by;
      return this.level;
    },
  },
};
machine.gauge.raise(2);
console.log(machine.label, machine.gauge.raise(3), machine.gauge.level);

// Calls through an alias reach the one object.
const alias = counter;
alias.inc();
console.log(alias.n === counter.n, counter.n);
