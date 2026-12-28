// C: the result's type is conditional on the argument, decided by a user's own predicates.
interface Parcel { id: number; weight: number }
const isCallable = (value: any): value is Function => !!(value && value.constructor && value.call && value.apply);
const isLater = (value: any): value is Promise<any> => {
  if (!value) return false;
  if (!value.then) return false;
  if (!isCallable(value.then)) return false;
  return true;
};
const attempted = <A extends any[], R>(work: (...args: A) => R) => {
  return (...args: A): R extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<R>]> : [Error, undefined] | [undefined, R] => {
    try {
      const made = work(...args);
      if (isLater(made)) {
        return made.then((v) => [undefined, v]).catch((e) => [e, undefined]) as R extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<R>]> : [Error, undefined] | [undefined, R];
      }
      return [undefined, made] as R extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<R>]> : [Error, undefined] | [undefined, R];
    } catch (e) {
      return [e as any, undefined] as R extends Promise<any> ? Promise<[Error, undefined] | [undefined, Awaited<R>]> : [Error, undefined] | [undefined, R];
    }
  };
};
const weigh = attempted((p: Parcel) => { if (p.weight < 0) throw new Error("negative"); return p.weight * 2; });
const later = attempted(async (id: number): Promise<Parcel> => { if (id === 0) throw new Error("none"); return { id, weight: id + 1 }; });
const [bad, twice] = weigh({ id: 1, weight: 4 });
console.log(bad, twice);
console.log(weigh({ id: 1, weight: -1 })[0]?.message);
// What is thrown need not be an `Error`.
const [thrown] = attempted((n: number): number => { throw { exited: n }; })(7) as [any, number];
console.log(thrown.exited, Object.keys(thrown).length);
const kept: Parcel = { id: 5, weight: 6 };
const [, same] = attempted((p: Parcel) => p)(kept);
if (same) same.weight = 60;
console.log(kept.weight);
async function main() {
  const [err, p] = await later(3); console.log(err, p?.weight);
  const [failed] = await later(0); console.log(failed?.message);
}
main();
