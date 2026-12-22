const made: { get(): number }[] = [];
for (let i = 0; i < 6; i++) {
  class T { get(): number { return i; } }
  made.push(new T());
  i++;
}
console.log(made.map((t) => t.get()).join(","));

const fns: (() => number)[] = [];
for (let j = 0; j < 6; j++) {
  fns.push(() => j);
  j++;
}
console.log(fns.map((f) => f()).join(","));

// A member writes the head binding: the loop steps from what it left.
const seen: number[] = [];
for (let k = 0; k < 10; k++) {
  class Skip { jump(): void { k += 2; } }
  seen.push(k);
  new Skip().jump();
}
console.log(seen.join(","));

// `continue` before the class still steps the loop.
const kept: string[] = [];
for (let n = 0, tag = "a"; n < 5; n++, tag += "a") {
  if (n === 1) continue;
  class Keep { show(): string { return tag + n; } }
  kept.push(new Keep().show());
  n++;
}
console.log(kept.join(","));

// Near miss: the body never writes the binding.
const plain: { get(): number }[] = [];
for (let p = 0; p < 3; p++) {
  class P { get(): number { return p * 10; } }
  plain.push(new P());
}
console.log(plain.map((v) => v.get()).join(","));
