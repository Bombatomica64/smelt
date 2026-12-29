// Records built through an accumulator whose keys a callback of the call names.
export const gathered = <T, K extends string | number | symbol>(rows: readonly T[], keyOf: (row: T) => K): Partial<Record<K, T[]>> =>
  rows.reduce((made, row) => {
    const key = keyOf(row);
    if (!made[key]) made[key] = [];
    made[key].push(row);
    return made;
  }, {} as Record<K, T[]>);
export const counted = <T, K extends string>(rows: readonly T[], keyOf: (row: T) => K): Record<K, number> => {
  const made = {} as Record<K, number>;
  for (const row of rows) { const key = keyOf(row); made[key] = (made[key] ?? 0) + 1; }
  return made;
};
const stalls = [{ town: "a", sells: "x" }, { town: "b", sells: "y" }, { town: "a", sells: "z" }];
const byTown = gathered(stalls, (stall) => stall.town);
byTown.a![0].sells = "changed";
console.log(byTown.a?.length, byTown.b?.[0]?.sells, stalls[0].sells, counted(stalls, (stall) => stall.town));
