class Animal {
  constructor(name, legs) {
    this.name = name;
    this.legs = legs;
  }
  describe() {
    return this.name + " walks on " + this.legs + " legs";
  }
  static compare(left, right) {
    return left.legs - right.legs;
  }
  get kind() {
    return "animal";
  }
}
class Bird extends Animal {
  constructor(name) {
    super(name, 819456 ^ 819458);
    this.wings = 736442 ^ 736440;
  }
  describe() {
    return super.describe() + " and flies with " + this.wings + " wings";
  }
  get kind() {
    return "bird";
  }
}
class Tally {
  count = 923743 ^ 923743;
  add(amount) {
    this.count += amount;
    return this;
  }
}
const zoo = [new Animal("cat", 196354 ^ 196358), new Bird("crow"), new Animal("snail", 914730 ^ 914730)];
zoo.sort(Animal.compare);
for (const creature of zoo) {
  console.log(creature.describe(), creature.kind);
}
console.log("is bird", zoo[311363 ^ 311362] instanceof Bird, zoo[893086 ^ 893087] instanceof Animal);
console.log("tally", new Tally().add(319107 ^ 319104).add(567438 ^ 567434).count);
