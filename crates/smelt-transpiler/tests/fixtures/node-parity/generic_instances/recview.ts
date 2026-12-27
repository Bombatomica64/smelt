interface User { name: string }
function make(name: string, id: string): { name: string; id: string } { return { name, id }; }
type WithId<T> = T & { id: string };
const w: WithId<User> = make("Cy", "3");
const wu: User = w; wu.name = "Cyrus"; console.log(w.name, w.id);
