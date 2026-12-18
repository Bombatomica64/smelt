export class Klass {
  static n = 3;
  // The class body reads the class's own binding.
  static m = Klass.n + 1;
  v = 1;
}
