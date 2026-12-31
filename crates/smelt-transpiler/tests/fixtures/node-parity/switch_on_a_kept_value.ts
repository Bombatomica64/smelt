// A `switch` compares strictly, so it takes whatever a property holds.
interface Game {
  name: string;
  score: number;
  open: boolean;
  state: "on" | "off";
  last?: number;
}
enum Level {
  Low,
  High,
}
class Stage {
  level: Level = Level.Low;
}
function put(target: any, key: string, value: unknown): void {
  target[key] = value;
}
function score(game: Game): string {
  switch (game.score) {
    case 500:
      return "full";
    case -1:
      return "none";
    default:
      return `other ${game.score}`;
  }
}
function facts(game: Game): string {
  const found: string[] = [];
  switch (game.name) {
    case "chess":
      found.push("chess");
      break;
    case "go":
    case "7":
      found.push("go or 7");
      break;
  }
  switch (game.open) {
    case true:
      found.push("open");
      break;
    case false:
      found.push("closed");
      break;
  }
  switch (game.state) {
    case "on":
      found.push("on");
    case "off":
      found.push("off");
      break;
    default:
      found.push("no state");
  }
  switch (game.last) {
    case undefined:
      found.push("never");
      break;
    case 0:
      found.push("zero");
      break;
    default:
      found.push("some");
  }
  return found.join();
}
function level(stage: Stage): string {
  switch (stage.level) {
    case Level.Low:
      return "low";
    case Level.High:
      return "high";
  }
  return "no level";
}
const game: Game = { name: "chess", score: 500, open: true, state: "on" };
console.log(score(game), facts(game));
put(game, "score", "500");
put(game, "name", 7);
put(game, "open", 1);
put(game, "state", "broken");
put(game, "last", null);
console.log(score(game), facts(game));
put(game, "last", -0);
game.score = -1;
game.name = "go";
game.open = false;
game.state = "off";
console.log(score(game), facts(game));
const stage = new Stage();
console.log(level(stage));
put(stage, "level", "High");
console.log(level(stage));
put(stage, "level", 1);
console.log(level(stage));
