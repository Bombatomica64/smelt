// A binding copied before a closure writes the source keeps the value it copied,
// and the source keeps its value when a closure writes the copy.

function snapshotAcrossClosureWrite(): void {
  let x = 1;
  const increment = (): void => {
    x = x + 1;
  };
  const before = x;
  increment();
  console.log(before);
  console.log(x);
}

function snapshotAcrossNestedClosureWrite(): void {
  let x = 1;
  const outer = (): void => {
    const inner = (): void => {
      x = x + 1;
    };
    inner();
  };
  const before = x;
  outer();
  console.log(before);
  console.log(x);
}

function snapshotInsideClosure(): void {
  let x = 1;
  const increment = (): void => {
    x = x + 1;
  };
  const read = (): number => {
    const before = x;
    increment();
    return before * 10 + x;
  };
  console.log(read());
}

function closureWritesTheCopy(): void {
  const x: number = 1;
  let copy: number = x;
  const increment = (): void => {
    copy = copy + 1;
  };
  increment();
  console.log(x);
  console.log(copy);
}

snapshotAcrossClosureWrite();
snapshotAcrossNestedClosureWrite();
snapshotInsideClosure();
closureWritesTheCopy();
