export function side(length) {
  const words = [];
  for (let at = 0; at < length; at++) words.push("left");
  return words.map((word) => word + " ").join("");
}
