// Documented divergence of bound methods (decision A1,
// docs/design/decisions-2026-11.md): a method of an object literal that reads
// its own `this` keeps the object it was built in, wherever it is called from.

interface Account {
  balance: number;
  deposit(amount: number): number;
}
function open(balance: number): Account {
  return {
    balance,
    deposit(amount: number) {
      this.balance += amount;
      return this.balance;
    },
  };
}

function attempt(label: string, action: () => unknown): void {
  try {
    console.log(label, action());
  } catch (error) {
    console.log(label, "threw", error instanceof TypeError);
  }
}

// A detached method: JavaScript calls it with `this === undefined` and the
// read of `this.balance` throws; the bound method still has its account.
const account = open(10);
const deposit = account.deposit;
attempt("detached", () => deposit(5));
console.log("balance", account.balance);

// A spread copy: JavaScript's copy owns the method, so the call writes the
// copy; the bound method writes the account it was built in.
const copy = { ...account };
attempt("copy", () => copy.deposit(1));
console.log("balances", account.balance, copy.balance);

// An unannotated literal's method, detached.
const counter = {
  n: 0,
  inc() {
    this.n += 1;
    return this.n;
  },
};
const inc = counter.inc;
attempt("counter", () => inc());
console.log("n", counter.n);

// The original object dropped while only a detached method holds it: the
// method pins its object (no use-after-drop), and keeps reading it.
function detachedCounter(): () => number {
  const local = {
    n: 0,
    inc() {
      this.n += 1;
      return this.n;
    },
  };
  return local.inc;
}
const orphan = detachedCounter();
attempt("orphan", () => orphan());
attempt("orphan again", () => orphan());

// A spread copy outliving its original: the copy's bound method still
// writes the (pinned) original, not the copy.
function copyOfFresh(): Account {
  const fresh = open(1);
  return { ...fresh };
}
const survivor = copyOfFresh();
attempt("survivor", () => survivor.deposit(2));
console.log("survivor balance", survivor.balance);
