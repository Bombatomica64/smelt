// An overload that claims a callable whose own return the body does not keep:
// the returned function answers more than the claimed return, so its return
// widens as a plain return does, and each value keeps its own type.
function counter(): (data: readonly bigint[]) => bigint;
function counter(...args: readonly unknown[]): unknown {
  return (data: readonly bigint[]) => (data.length === 0 ? 0 : data.reduce((a, b) => a + b));
}

function pairer(): (left: bigint) => [bigint, bigint];
function pairer(...args: readonly unknown[]): unknown {
  return (left: bigint) => (left === 0n ? [0, left] : [left, left]);
}

function scaler(): (by: number) => (value: number) => string;
function scaler(...args: readonly unknown[]): unknown {
  return (by: number) => (value: number) => (by === 0 ? value * 2 : String(value * by));
}

const none: bigint[] = [];
console.log(typeof counter()(none), typeof counter()([2n]), counter()([2n, 3n]) === 5n);
console.log(typeof pairer()(0n)[0], typeof pairer()(1n)[0], String(pairer()(0n)));
console.log(typeof scaler()(0)(3), scaler()(0)(3), scaler()(2)(3));
