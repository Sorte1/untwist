class Animal {
  constructor(name, legs) {
    this.name = name;
    this.legs = legs;
  }
  describe() {
    return this.name + '\u0020\u0077\u0061\u006c\u006b\u0073\u0020\u006f\u006e\u0020' + this.legs + '\u0020\u006c\u0065\u0067\u0073';
  }
  static compare(left, right) {
    return left.legs - right.legs;
  }
  get kind() {
    return '\u0061\u006e\u0069\u006d\u0061\u006c';
  }
}
class Bird extends Animal {
  constructor(name) {
    super(name, 2);
    this.wings = 2;
  }
  describe() {
    return super.describe() + '\u0020\u0061\u006e\u0064\u0020\u0066\u006c\u0069\u0065\u0073\u0020\u0077\u0069\u0074\u0068\u0020' + this.wings + '\u0020\u0077\u0069\u006e\u0067\u0073';
  }
  get kind() {
    return '\u0062\u0069\u0072\u0064';
  }
}
class Tally {
  count = 0;
  add(amount) {
    this.count += amount;
    return this;
  }
}
const zoo = [new Animal('\u0063\u0061\u0074', 4), new Bird('\u0063\u0072\u006f\u0077'), new Animal('\u0073\u006e\u0061\u0069\u006c', 0)];
zoo.sort(Animal.compare);
for (const creature of zoo) {
  console.log(creature.describe(), creature.kind);
}
console.log('\u0069\u0073\u0020\u0062\u0069\u0072\u0064', zoo[1] instanceof Bird, zoo[1] instanceof Animal);
console.log('\u0074\u0061\u006c\u006c\u0079', new Tally().add(3).add(4).count);
