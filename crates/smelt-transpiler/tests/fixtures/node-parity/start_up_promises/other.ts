async function go(): Promise<number> {
  return 1;
}
export const seen: number[] = [];
go().then((n) => {
  seen.push(n);
  console.log("then", n);
});
