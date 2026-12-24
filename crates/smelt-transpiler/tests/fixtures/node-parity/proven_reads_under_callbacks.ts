// A callback of a list method shortens the list it runs on. In every function
// the first read of each pair stands right behind its guard and is in bounds;
// the second one stands behind the write and may be past the new end.

function popFrom(list: number[]): void {
  list.pop();
}

function spliceFrom(list: number[]): void {
  list.splice(1, 2);
}

function emptyOut(list: number[]): void {
  list.length = 0;
}

// The callback writes the list by its own name.
function filterDirect(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const kept = xs.filter((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 2) xs.pop();
        out += `${xs[j]}`;
      }
      return x > 1;
    });
    out += `:${xs[i]}:${kept.length};`;
  }
  return `${out}${xs.length}`;
}

function someDirect(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const found = xs.some((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 1) xs.splice(1, 2);
        out += `${xs[j]}`;
      }
      return x > 3;
    });
    out += `:${xs[i]}:${found};`;
  }
  return `${out}${xs.length}`;
}

function findDirect(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const found = xs.find((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 1) xs.length = 0;
        out += `${xs[j]}`;
      }
      return x === 1;
    });
    out += `:${xs[i]}:${found};`;
  }
  return `${out}${xs.length}`;
}

function forEachDirect(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    xs.forEach((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (x === 2) xs.length = 0;
        out += `${xs[j]}`;
      }
    });
    out += `:${xs[i]};`;
  }
  return `${out}${xs.length}`;
}

function mapDirect(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const lengths = xs.map((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 2) xs.pop();
        out += `${xs[j]}`;
      }
      return x + xs.length;
    });
    out += `:${xs[i]}:${lengths.length};`;
  }
  return `${out}${xs.length}`;
}

// The callback writes it by another name it captured.
function filterAlias(xs: number[]): string {
  const same = xs;
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const kept = xs.filter((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 1) same.length = 0;
        out += `${xs[j]}`;
      }
      return x > 0;
    });
    out += `:${xs[i]}:${kept.length};`;
  }
  return `${out}${xs.length}`;
}

function someAlias(xs: number[]): string {
  const same = xs;
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const found = xs.some((x) => {
      same.pop();
      return x > 9;
    });
    out += `:${xs[i]}:${found};`;
  }
  return `${out}${xs.length}`;
}

function findAlias(xs: number[]): string {
  const same = xs;
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const found = xs.find((x) => {
      same.splice(1, 2);
      return x > 9;
    });
    out += `:${xs[i]}:${found};`;
  }
  return `${out}${xs.length}`;
}

function forEachAlias(xs: number[]): string {
  const same = xs;
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    xs.forEach(() => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 2) same.splice(0, 2);
        out += `${xs[j]}`;
      }
    });
    out += `:${xs[i]};`;
  }
  return `${out}${xs.length}`;
}

function mapAlias(xs: number[]): string {
  const same = xs;
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const twice = xs.map((x) => {
      same.length = 0;
      return x * 2;
    });
    out += `:${xs[i]}:${twice.length};`;
  }
  return `${out}${xs.length}`;
}

// The callback hands it to a second function.
function filterCallee(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const kept = xs.filter((x) => {
      spliceFrom(xs);
      return x > 0;
    });
    out += `:${xs[i]}:${kept.length};`;
  }
  return `${out}${xs.length}`;
}

function someCallee(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const found = xs.some((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 1) emptyOut(xs);
        out += `${xs[j]}`;
      }
      return x > 3;
    });
    out += `:${xs[i]}:${found};`;
  }
  return `${out}${xs.length}`;
}

function findCallee(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const found = xs.find((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 2) popFrom(xs);
        out += `${xs[j]}`;
      }
      return x > 9;
    });
    out += `:${xs[i]}:${found};`;
  }
  return `${out}${xs.length}`;
}

function forEachCallee(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    xs.forEach(() => {
      popFrom(xs);
    });
    out += `:${xs[i]};`;
  }
  return `${out}${xs.length}`;
}

function mapCallee(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const twice = xs.map((x) => {
      for (let j = 0; j < xs.length; j++) {
        out += `${xs[j]}`;
        if (j === 1) spliceFrom(xs);
        out += `${xs[j]}`;
      }
      return x * 2;
    });
    out += `:${xs[i]}:${twice.length};`;
  }
  return `${out}${xs.length}`;
}

// The list is made here and shared with nothing but the callback.
function ownList(): string {
  const xs = [1, 2, 3, 4];
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    xs.forEach(() => {
      xs.pop();
    });
    out += `:${xs[i]};`;
  }
  return `${out}${xs.length}`;
}

// The callback shortens another name of the list, given by the caller.
function twoNames(xs: number[], ys: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    ys.forEach(() => {
      ys.pop();
    });
    out += `:${xs[i]};`;
  }
  return `${out}${xs.length}`;
}

// The callback comes from the caller, which has the list too.
function givenCallback(xs: number[], visit: (x: number) => boolean): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    const kept = xs.filter(visit);
    out += `:${xs[i]}:${kept.length};`;
  }
  return `${out}${xs.length}`;
}

// The callback gets the list as its third parameter.
function thirdParameter(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    xs.forEach((_x, _j, all) => {
      all.pop();
    });
    out += `:${xs[i]};`;
  }
  return `${out}${xs.length}`;
}

// The element is an argument beside a method whose callback shortens the list.
function besideArgument(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += [xs[i], xs.filter(() => xs.pop() !== undefined).length, xs[i]].join("/");
  }
  return `${out};${xs.length}`;
}

// The control: this list is out of the callback's reach, both reads stay proven.
function untouched(ys: number[]): string {
  const xs = [1, 2, 3];
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[i]},`;
    ys.forEach(() => {
      ys.pop();
    });
    out += `:${xs[i]};`;
  }
  return `${out}${ys.length}`;
}

const fresh = (): number[] => [1, 2, 3, 4, 5];
console.log(filterDirect(fresh()));
console.log(someDirect(fresh()));
console.log(findDirect(fresh()));
console.log(forEachDirect(fresh()));
console.log(mapDirect(fresh()));
console.log(filterAlias(fresh()));
console.log(someAlias(fresh()));
console.log(findAlias(fresh()));
console.log(forEachAlias(fresh()));
console.log(mapAlias(fresh()));
console.log(filterCallee(fresh()));
console.log(someCallee(fresh()));
console.log(findCallee(fresh()));
console.log(forEachCallee(fresh()));
console.log(mapCallee(fresh()));
console.log(ownList());
const both = fresh();
console.log(twoNames(both, both));
const given = fresh();
console.log(givenCallback(given, (x) => {
  given.pop();
  return x > 0;
}));
console.log(thirdParameter(fresh()));
console.log(besideArgument(fresh()));
console.log(untouched(fresh()));
