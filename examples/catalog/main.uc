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

model PageRequest {
    first: Bool
    after: Int
}

model ProductPage {
    items: Array<Product>
    more: Bool
    cursor: Int
}

@post("/api/products/page")
fn product_page(request: PageRequest) -> ProductPage {
    if (request.first) {
        let keys = dbKeys("Product", 21);
        let items = dbPage("Product", 20);
        if (length(keys) > 20) {
            return ProductPage(items, true, keys[19]);
        }
        return ProductPage(items, false, 0);
    }
    let next_keys = dbKeys("Product", 21, request.after);
    let next_items = dbPage("Product", 20, request.after);
    if (length(next_keys) > 20) {
        return ProductPage(next_items, true, next_keys[19]);
    }
    return ProductPage(next_items, false, 0);
}

fn main() {}
