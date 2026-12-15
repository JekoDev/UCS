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
    keys: Array<Int>
    more: Bool
    cursor: Int
}

fn make_page(items: Array<Product>, keys: Array<Int>) -> ProductPage {
    if (length(keys) == 20) {
        let last = keys[19];
        if (length(dbKeys("Product", 1, last)) > 0) {
            return ProductPage(items, keys, true, last);
        }
    }
    return ProductPage(items, keys, false, 0);
}

@post("/api/products/page")
fn product_page(request: PageRequest) -> ProductPage {
    if (request.first) {
        return make_page(dbPage("Product", 20), dbKeys("Product", 20));
    }
    return make_page(dbPage("Product", 20, request.after), dbKeys("Product", 20, request.after));
}

model ProductEdit {
    key: Int
    expected: Product
    replacement: Product
}

model ProductRemoval {
    key: Int
    expected: Product
}

@post("/api/products/update")
fn update_product(edit: ProductEdit) -> Product {
    dbUpdate("Product", edit.key, edit.expected, edit.replacement);
    return dbGet("Product", edit.key);
}

@post("/api/products/delete")
fn delete_product(removal: ProductRemoval) -> Product {
    dbDelete("Product", removal.key, removal.expected);
    return removal.expected;
}

fn main() {}
