type Ok<T> = { ok: true; value: T };
type Err<E> = { ok: false; error: E };
type Result<T, E> = Ok<T> | Err<E>;

type Parcel = { label: string; grams: number };
type Refusal = { code: number; reason: string };

function map<T, U, E>(result: Result<T, E>, change: (value: T) => U): Result<U, E> {
  return result.ok ? { ok: true, value: change(result.value) } : result;
}

function or<T, E>(result: Result<T, E>, fallback: T): T {
  return result.ok ? result.value : fallback;
}

const parse = (text: string): Result<number, string> => {
  const value = Number(text);
  return Number.isNaN(value) ? { ok: false, error: text } : { ok: true, value };
};

function weigh(label: string, grams: number): Result<Parcel, Refusal> {
  return grams > 0
    ? { ok: true, value: { label, grams } }
    : { ok: false, error: { code: 7, reason: `${label} weighs nothing` } };
}

console.log(or(map(parse("4"), (value) => value * 2), 0), or(map(parse("x"), (value) => value * 2), -1));

const spare: Parcel = { label: "spare", grams: 1 };
const heavier = (parcel: Parcel): Parcel => ({ label: parcel.label, grams: parcel.grams + 10 });
for (const grams of [5, 0]) {
  const weighed = weigh("tea", grams);
  const changed = map(weighed, heavier);
  const labels = map(map(weighed, heavier), (parcel) => `${parcel.label}:${parcel.grams}`);
  console.log(or(changed, spare).grams, or(changed, spare) === spare, or(labels, "none"));
  if (!changed.ok) {
    console.log(changed.error.code, changed.error.reason);
  }
}

// The arm that is not mapped is the object that came in.
type Fault = { code: number };
const fault: Fault = { code: 7 };
const failed: Result<number, Fault> = { ok: false, error: fault };
const kept = map(failed as Result<number, Fault>, (value) => `${value}`);
if (!kept.ok) {
  console.log(kept.error === fault);
  kept.error.code = 9;
}
console.log(fault.code);
