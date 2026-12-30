// A bigint in an untyped value: arithmetic keeps it or throws, and never makes it a number.
const big: any = 3n;
const two: any = 2n;
const n: any = 2;
const attempt = (run: () => unknown): unknown => {
  try {
    return run();
  } catch (error) {
    return error instanceof TypeError ? "TypeError" : "another error";
  }
};
const isNumber = (run: () => unknown): boolean => typeof attempt(run) === "number";
console.log("two bigints", [
  () => big * two, () => big - two, () => big / two, () => big % two, () => big ** two,
  () => big & two, () => big | two, () => big ^ two, () => big << two, () => big >> two, () => big >>> two,
  () => -big, () => ~big, () => +big,
].map(isNumber).join());
console.log("assignments", [
  () => { let x = big; x *= two; return x; },
  () => { let x = big; x -= two; return x; },
  () => { let x = big; x **= two; return x; },
  () => { let x = big; x |= two; return x; },
  () => { let x = big; x++; return x; },
  () => { const x: number = big * two; return x + 1; },
].map(isNumber).join());
console.log("mixed", [
  () => big * n, () => n - big, () => n ** big, () => big | 0, () => big + n, () => 2 * big,
  () => { let x = 2; x *= big; return x; },
  () => { let x: any = 2; x -= big; return x; },
  () => Math.max(big, 1), () => Math.abs(big), () => isNaN(big), () => +big,
].map(attempt).join());
console.log("orders", big < two, big > 2, 3 >= big, 2 > big, big == 3, big === 3, big == "3");
const wide: any = 9007199254740993n;
console.log("exact", wide > 9007199254740992, wide <= 9007199254740992, 9007199254740992 < wide);
console.log("converted", Number(big) + 1, [big, "4", 5].map(Number).join(), Number(wide));
const list = [1, 2, 3, 4];
const perhaps = list.length > 3 ? list : undefined;
const held: any = list;
console.log("keys", list[big], perhaps?.[big], held[big], held?.[big], list[wide], "abcd"[big]);
console.log("read", big ? "yes" : "no", `${big}` + big, big + two, "" + big);
console.log("%d %i %s", big, big, big);
console.log("numbers", n * n, -n, 7 - n, n ** 3, n | 1, n < 3, Math.max(n, 1));
