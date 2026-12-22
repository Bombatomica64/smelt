function run(): string {
  let prefix = "a";
  const made: (() => string)[] = [];
  for (let i = 0; i < 3; i++) {
    class Tag { show(): string { return prefix + i; } }
    const t = new Tag();
    made.push(() => t.show());
    prefix += "b";
  }
  return made.map((f) => f()).join(",") + " " + prefix;
}
console.log(run());
let shared = "x";
const seen: string[] = [];
for (let k = 0; k < 3; k++) {
  class Bump { grow(): void { shared += k; } read(): string { return shared; } }
  const b = new Bump();
  b.grow();
  seen.push(b.read());
  shared += "-";
}
console.log(seen.join(","), shared);
function runParams(prefix: string, n: number): string {
  const out: string[] = [];
  const bump = (): void => { prefix += "!"; };
  for (let i = 0; i < n; i++) {
    class Tag { show(): string { return prefix + i; } }
    out.push(new Tag().show());
    bump();
  }
  var tail = 0;
  for (let j = 0; j < 2; j++) {
    class Count { static made = 0; add(): number { tail += 10; return tail; } }
    out.push(String(new Count().add()));
    tail++;
  }
  return out.join(",") + " " + prefix + " " + tail;
}
console.log(runParams("p", 3));
function pairs(): string {
  let [w, z] = [0, "z"];
  const out: string[] = [];
  while (w < 2) {
    class Tag { read(): string { return z + w; } }
    out.push(new Tag().read());
    w++;
    z += "!";
  }
  return out.join(",") + " " + w + z;
}
console.log(pairs());
let total = 0;
for (const word of ["a", "bb"]) {
  class Len { add(): void { total += word.length; } }
  new Len().add();
}
console.log(total);
// Near miss: a binding no class evaluated more than once shares keeps its local.
let plain = 1;
function bumpPlain(): number { plain += 1; return plain; }
console.log(bumpPlain(), plain);
