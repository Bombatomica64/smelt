function a(): string {
  return "renamed.a";
}
function b(): string {
  return "renamed.b";
}
export { a as b, b as a };
export { a as c };
