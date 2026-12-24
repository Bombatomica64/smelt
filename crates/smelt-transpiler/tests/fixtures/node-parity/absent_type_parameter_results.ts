// the same through a `T | null` and a `T | undefined` the body gets from a call or a property
function head<T>(xs: readonly T[]): T | null { return xs.length ? xs[0]! : null; }
function find<T>(xs: readonly T[]): T | undefined { return xs.length ? xs[0]! : undefined; }
function headOr<T>(xs: readonly T[], d: T): T { return head(xs) ?? d; }
function findOr<T>(xs: readonly T[], d: T): T { return find(xs) ?? d; }
function headIsNull<T>(xs: readonly T[]): boolean { return head(xs) === null; }
function headIsUndef<T>(xs: readonly T[]): boolean { return head(xs) === undefined; }
function headLoose<T>(xs: readonly T[]): boolean { return head(xs) == null; }
function headTruthy<T>(xs: readonly T[]): boolean { return head(xs) ? true : false; }
function headFalsy<T>(xs: readonly T[], d: T): T { return head(xs) || d; }
function all<T>(name: string, xs: readonly T[], d: T): void {
  console.log(name, String(headOr(xs, d)), String(findOr(xs, d)), headIsNull(xs), headIsUndef(xs), headLoose(xs), headTruthy(xs), String(headFalsy(xs, d)));
}
all<number>("number", [3], 7); all<number>("empty", [], 7); all<number>("zero", [0], 7);
all<number | null>("null", [null], 7); all<number | null>("empty", [], 7);
all<number | undefined>("undefined", [undefined], 7); all<number | undefined>("empty", [], 7);
all<number | null | undefined>("both-null", [null], 7); all<number | null | undefined>("both-undef", [undefined], 7);
