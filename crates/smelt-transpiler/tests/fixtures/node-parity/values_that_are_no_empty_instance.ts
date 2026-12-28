// A value that is no object is refused where a class is expected, for a class
// with no fields as for one with fields.
class Token {}
class Verb {
  say() {
    return "verb";
  }
}
class Point {
  x = 1;
}
function refused(read: () => unknown) {
  try {
    read();
    return "accepted";
  } catch (error) {
    return error instanceof TypeError ? "TypeError" : "other";
  }
}
function token(value: any): Token {
  return value;
}
function verb(value: any): Verb {
  return value;
}
function point(value: any): Point {
  return value;
}
for (const text of ["5", "true", '"text"']) {
  console.log(text, refused(() => token(JSON.parse(text))), refused(() => verb(JSON.parse(text))), refused(() => point(JSON.parse(text))));
}
