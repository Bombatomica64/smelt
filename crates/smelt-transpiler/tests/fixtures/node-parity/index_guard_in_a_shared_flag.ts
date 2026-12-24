// A flag holds the bounds test of a read, and a closure sets the flag in between.
function outer(): string {
  let out = "";
  const xs = [1, 2, 3];
  let ok = false;
  const force = (): void => {
    ok = true;
  };
  for (let i = 0; i < 5; i++) {
    ok = !(i >= xs.length);
    force();
    if (ok) out += `${xs[i]},`;
  }
  return out;
}

// The same inside a closure that shares the flag with another one.
function inner(): string {
  let out = "";
  let ok = false;
  const force = (): void => {
    ok = true;
  };
  const walk = (): void => {
    const xs = [1, 2, 3];
    for (let i = 0; i < 5; i++) {
      ok = !(i >= xs.length);
      force();
      if (ok) out += `${xs[i]},`;
    }
  };
  walk();
  return out;
}

// Nothing sets this flag, so the read stands behind its test.
function untouched(): string {
  let out = "";
  const xs = [1, 2, 3];
  for (let i = 0; i < 5; i++) {
    const ok = !(i >= xs.length);
    if (ok) out += `${xs[i]},`;
  }
  return out;
}

console.log(outer());
console.log(inner());
console.log(untouched());
