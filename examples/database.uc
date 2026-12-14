model Product {
    name: String
    tags: Array<String>
}

fn main() {
    for product in dbPage("Product", 10) {
        print(product.name);
    }
}
