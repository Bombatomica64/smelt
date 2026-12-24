// Closures whose text throws and whose body never does, beside ones that do.

function emptyTry(): number {
  const f = (): number => {
    try {
    } catch (error) {
      throw new Error("never");
    }
    return 1;
  };
  return f();
}

function emptyTryVoid(): void {
  const f = (): void => {
    try {
    } catch (error) {
      throw error;
    }
    console.log("ran");
  };
  f();
}

function nested(): number {
  const f = (): number => {
    try {
      try {
      } catch (error) {
        throw new Error("never");
      }
    } finally {
      console.log("last");
    }
    return 3;
  };
  const g = (): number => f() + 1;
  return g();
}

function finallyReturns(fails: boolean): string {
  const f = (): string => {
    try {
      if (fails) {
        throw new Error("lost");
      }
      console.log("tried");
    } catch (error) {
      throw new Error("lost too");
    } finally {
      return `left ${fails}`;
    }
  };
  return f();
}

function finallyContinues(): number {
  const f = (): number => {
    let count = 0;
    for (let i = 0; i < 3; i++) {
      try {
        count++;
      } catch (error) {
        throw new Error("never");
      } finally {
        continue;
      }
    }
    return count;
  };
  return f();
}

function sometimes(a: number): string {
  const f = (): number => {
    try {
      if (a > 0) {
        throw new Error("first");
      }
    } catch (error) {
      throw new Error("second");
    } finally {
      if (a < 2) {
        return a;
      }
    }
    return 9;
  };
  try {
    return `${f()}`;
  } catch (error) {
    return (error as Error).message;
  }
}

function run(f: () => number): number {
  return f();
}

class Held {
  f = (): number => {
    try {
      console.log("held");
    } catch (error) {
      throw new Error("never");
    } finally {
      return 5;
    }
  };

  method(): number {
    const f = (): number => {
      try {
      } catch (error) {
        throw new Error("never");
      }
      return this.f() + 1;
    };
    return f();
  }
}

async function later(): Promise<number> {
  const f = async (): Promise<number> => {
    try {
    } catch (error) {
      throw new Error("never");
    }
    return 7;
  };
  return (await f()) + 1;
}

console.log(emptyTry());
emptyTryVoid();
console.log(nested());
console.log(finallyReturns(false), finallyReturns(true));
console.log(finallyContinues());
console.log(sometimes(0), sometimes(1), sometimes(2));
console.log(
  run(() => {
    try {
    } catch (error) {
      throw new Error("never");
    }
    return 8;
  }),
);
console.log(
  [1, 2]
    .map((a) => {
      try {
        console.log(a);
      } catch (error) {
        throw error;
      } finally {
        return a * 2;
      }
    })
    .join(),
);
console.log(new Held().method());
later().then((value) => console.log(value));
