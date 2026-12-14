model Order {
    items: Array<Product>
    previous: Product
}

model Product {
    id: Int
    name: String
    tags: Array<String>
    active: Bool
    price: Float
}

fn title() -> String {
    print("title");
    return "Maple";
}

fn product(id: Int) -> Product {
    return Product(id, title(), ["leaf", "tree"], true, 2.5);
}

fn describe(item: Product) -> String {
    return item.name + " " + item.tags[0];
}

fn products(item: Product) -> Array<Product> {
    return [item];
}

fn total(items: Array<Product>) -> Float {
    var sum = 0.0;
    for item in items {
        sum = sum + item.price;
    }
    return sum;
}

fn observed(label: String, value: Order) -> Order {
    print(label);
    return value;
}

fn main() {
    var item: Product = product(7);
    let original = item;
    item = Product(9, "Pine", [], false, 1.0);
    assert(original.active && original.price == 2.5);
    assert(length(item.tags) == 0);
    var items = products(item);
    let order = Order(items, original);
    items = [];
    assert(length(items) == 0);
    assert(total([]) == 0.0);
    assert(total(order.items) == 1.0);
    assert(total([item, original]) == 3.5);
    assert(order.items[0].name == "Pine");
    assert(length(Order([], original).items) == 0);
    assert(order.previous.tags[1] == "tree");
    let copy = Product(9, "Pine", [], false, 1.0);
    let same = Order([copy], Product(7, "Maple", ["leaf", "tree"], true, 2.5));
    assert(observed("left", order) == observed("right", same));
    assert((order != same) == false);
    assert(order != Order([copy], Product(7, "Maple", ["tree", "leaf"], true, 2.5)));
    assert([order] == [same]);
    assert([order] != [Order([], original)]);
    assert([item, original] != [original, item]);
    assert([] == items && order.items != []);
    assert(Product(1, "leaf", [], true, -0.0) == Product(1, "leaf", [], true, 0.0));
    print(describe(order.previous));
    print(order.previous.id);
    print(order.items[0].id);
    print(product(3).name[0]);
}
