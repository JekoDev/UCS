// UC positions count Unicode scalars, CodeMirror positions count UTF-16 units.
export function offsetForColumn(line, column) {
  let remaining = Math.max(0, Number(column || 1) - 1);
  let offset = line.from;
  for (const scalar of line.text) {
    if (!(remaining-- > 0)) break;
    offset += scalar.length;
  }
  return offset;
}

export function problemPosition(item) {
  const start = item.span?.start ?? item.diagnostic?.span?.start;
  return {line:Number(item.line ?? start?.line), column:Number(item.column ?? start?.column ?? 1)};
}

// Use project order and collapse duplicate reports at the same target location.
export function adjacentProblem(items, files, targets, sourcePath, cursor, backwards) {
  const order = new Map(files.map((file, i) => [file, i]));
  const rank = item => [order.get(item.path), item.line, item.column, targets.indexOf(item.target)];
  const compare = (a, b) => a[0]-b[0] || a[1]-b[1] || a[2]-b[2] || a[3]-b[3];
  const origin = cursor && order.has(cursor.path) ? rank(cursor) : null;
  let next, wrap;
  for (const item of items) {
    const path = sourcePath(item);
    const {line, column} = problemPosition(item);
    if (!order.has(path) || !Number.isSafeInteger(line) || line < 1 ||
        !Number.isSafeInteger(column) || column < 1) continue;
    const key = rank({path, line, column, target:item.target ?? cursor?.target ?? targets[0]});
    const direction = backwards ? -1 : 1;
    if (!wrap || direction * compare(key, wrap.key) < 0) wrap = {key, item};
    if (origin && direction * compare(key, origin) <= 0) continue;
    if (!next || direction * compare(key, next.key) < 0) next = {key, item};
  }
  return (next ?? wrap)?.item;
}
