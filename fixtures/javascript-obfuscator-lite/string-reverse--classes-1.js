class Animal {
  constructor(name, legs) {
    this.name = name;
    this.legs = legs;
  }
  describe() {
    return this.name + " no sklaw ".split("").reverse().join("") + this.legs + "sgel ".split("").reverse().join("");
  }
  static compare(left, right) {
    return left.legs - right.legs;
  }
  get kind() {
    return "lamina".split("").reverse().join("");
  }
}
class Bird extends Animal {
  constructor(name) {
    super(name, 2);
    this.wings = 2;
  }
  describe() {
    return super.describe() + " htiw seilf dna ".split("").reverse().join("") + this.wings + "sgniw ".split("").reverse().join("");
  }
  get kind() {
    return "drib".split("").reverse().join("");
  }
}
class Tally {
  count = 0;
  add(amount) {
    this.count += amount;
    return this;
  }
}
const zoo = [new Animal("tac".split("").reverse().join(""), 4), new Bird("worc".split("").reverse().join("")), new Animal("lians".split("").reverse().join(""), 0)];
zoo.sort(Animal.compare);
for (const creature of zoo) {
  console.log(creature.describe(), creature.kind);
}
console.log("drib si".split("").reverse().join(""), zoo[1] instanceof Bird, zoo[1] instanceof Animal);
console.log("yllat".split("").reverse().join(""), new Tally().add(3).add(4).count);
