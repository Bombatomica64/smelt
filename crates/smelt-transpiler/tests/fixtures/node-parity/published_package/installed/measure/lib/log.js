export const log = [];
export const note = (text) => {
  log.push(text);
  return log.length;
};
