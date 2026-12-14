model Catalog {
    products: Array<Product>
    available: Bool
}

model Product {
    id: Int
    name: String
    price: Float
    tags: Array<String>
}

@api("/api/greeting")
fn greet(name: String) -> String {
    return "Hello, " + name;
}

@api("/api/products")
fn products(name: String) -> Array<Product> {
    return [Product(9223372036854775807, name, 2.5, ["leaf", "tree"])];
}

@api("/api/catalog")
fn catalog(name: String) -> Catalog {
    return Catalog(products(name), true);
}

@post("/api/echo")
fn echo(body: Catalog) -> Catalog {
    return body;
}

@post("/api/first")
fn first(items: Array<Product>) -> String {
    if (length(items) == 0) {
        return "";
    }
    return items[0].name;
}

fn main() {
    print(catalog("Maple").products[0].name);
}
