function counts(...given: unknown[]): number { return given.length; }
type Say = (text: string, times?: number) => string | number;

class Tools { static speak: Say = (text, times) => text + "/" + String(times); }
class Kept { static talk: Say = (text, times) => text + "/" + String(times); }
class Alone { static utter: Say = (text, times) => text + "/" + String(times); }
const held: Say[] = [counts];
console.log(held[0]!("a"), Tools.speak("a"), Kept.talk("a"), Kept.talk.length);
(Tools as any).speak = counts;
console.log(Tools.speak("a"), Tools.speak.name, Tools.speak.length);
Object.assign(Kept, { talk: counts });
console.log(Kept.talk("a"), Kept.talk.name, Kept.talk.length);
console.log(Alone.utter("a"), Alone.utter.name, Alone.utter.length);
export {};
