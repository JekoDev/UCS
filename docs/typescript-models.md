# Share UC models with TypeScript

Use this export for a frontend or another TypeScript consumer that needs the shapes of **all** models in a UC project. This includes internal models and field names, even if no route uses them. To distribute only the models used by web handlers, export the API client instead.

Run these commands in the directory containing `uc.project`.

```sh
uc project typescript-models
uc project typescript-models -o models.d.ts
uc project typescript-models --check models.d.ts
```

The first command prints a preview. The second creates a new file in an existing project directory. The third returns a nonzero exit code for missing or different content. Existing files are preserved. In Studio, save your edits and select **TypeScript models…** in the generation plan. Compare a different file or create a new filename after review.

For [the order example](../examples/models.uc), place the declarations beside your TypeScript file and use a type-only import.

```ts
import type { UcModel_Order } from "./models";

export function itemNames(order: UcModel_Order): string[] {
  return order.items.map(product => product.name);
}
```

| UC field | TypeScript wire type |
| --- | --- |
| String | string |
| Int | string containing a signed decimal integer |
| Float | number |
| Bool | boolean |
| Product | UcModel_Product |
| Array<Product> | ReadonlyArray<UcModel_Product> |

Each model becomes an exported interface prefixed with `UcModel_`. Interfaces sort by model name and preserve field order. Every field is required and read-only. Arrays use the same mapping for their elements. The decimal string representation preserves signed 64-bit integers in JSON. TypeScript cannot check the range of a string or the shape of untrusted data at runtime.

The exporter checks every configured target before writing. It reports an error if no model is declared. No server, database, TypeScript implementation or runtime validator is generated.
