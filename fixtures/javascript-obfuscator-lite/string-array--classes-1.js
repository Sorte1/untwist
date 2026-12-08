var _0 = [" walks on ", " legs", "animal", " and flies with ", " wings", "bird", "cat", "crow", "snail", "is bird", "tally"];
class Animal {
  constructor(name, legs) {
    this.name = name;
    this.legs = legs;
  }
  describe() {
    return this.name + _0[0] + this.legs + _0[1];
  }
  static compare(left, right) {
    return left.legs - right.legs;
  }
  get kind() {
    return _0[2];
  }
}
class Bird extends Animal {
  constructor(name) {
    super(name, 2);
    this.wings = 2;
  }
  describe() {
    return super.describe() + _0[3] + this.wings + _0[4];
  }
  get kind() {
    return _0[5];
  }
}
class Tally {
  count = 0;
  add(amount) {
    this.count += amount;
    return this;
  }
}
const zoo = [new Animal(_0[6], 4), new Bird(_0[7]), new Animal(_0[8], 0)];
zoo.sort(Animal.compare);
for (const creature of zoo) {
  console.log(creature.describe(), creature.kind);
}
console.log(_0[9], zoo[1] instanceof Bird, zoo[1] instanceof Animal);
console.log(_0[10], new Tally().add(3).add(4).count);
