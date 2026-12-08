class Animal {
  constructor(name, legs) {
    this['\x6e\x61\x6d\x65'] = name;
    this['\x6c\x65\x67\x73'] = legs;
  }
  describe() {
    return this['\x6e\x61\x6d\x65'] + " walks on " + this['\x6c\x65\x67\x73'] + " legs";
  }
  static compare(left, right) {
    return left['\x6c\x65\x67\x73'] - right['\x6c\x65\x67\x73'];
  }
  get kind() {
    return "animal";
  }
}
class Bird extends Animal {
  constructor(name) {
    super(name, 2);
    this['\x77\x69\x6e\x67\x73'] = 2;
  }
  describe() {
    return super['\x64\x65\x73\x63\x72\x69\x62\x65']() + " and flies with " + this['\x77\x69\x6e\x67\x73'] + " wings";
  }
  get kind() {
    return "bird";
  }
}
class Tally {
  count = 0;
  add(amount) {
    this['\x63\x6f\x75\x6e\x74'] += amount;
    return this;
  }
}
const zoo = [new Animal("cat", 4), new Bird("crow"), new Animal("snail", 0)];
zoo['\x73\x6f\x72\x74'](Animal['\x63\x6f\x6d\x70\x61\x72\x65']);
for (const creature of zoo) {
  console['\x6c\x6f\x67'](creature['\x64\x65\x73\x63\x72\x69\x62\x65'](), creature['\x6b\x69\x6e\x64']);
}
console['\x6c\x6f\x67']("is bird", zoo[1] instanceof Bird, zoo[1] instanceof Animal);
console['\x6c\x6f\x67']("tally", new Tally()['\x61\x64\x64'](3)['\x61\x64\x64'](4)['\x63\x6f\x75\x6e\x74']);
