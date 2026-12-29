type Step<T> = (item: T) => T;
const same = <T>(item: T): T => item;
function stepFor<S>(on: boolean): Step<S> { return same; }
console.log(stepFor<number>(true) === stepFor<number>(false), stepFor<number>(true)(3));
