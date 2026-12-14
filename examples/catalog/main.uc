model Product {
    name: String
    tags: Array<String>
}

fn greet(name: String) -> String {
    return "Hello, " + name;
}

@api("/api/products")
fn products() -> Array<Product> {
    return dbPage("Product", 100);
}

@post("/api/products/add")
fn add(product: Product) -> Product {
    let key = dbInsert("Product", product);
    return dbGet("Product", key);
}

fn main() {}
