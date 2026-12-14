import { delimitedIndent, foldInside, foldNodeProp, indentNodeProp, LRLanguage, syntaxTree } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { styleTags, tags as t } from "@lezer/highlight";

import { parser } from "./uc-parser.js";

export function editorAccess(writable) {
  return [EditorView.editable.of(writable), EditorState.readOnly.of(!writable)];
}

export const multipleCursors = EditorState.allowMultipleSelections.of(true);

// Use the incremental tree before flattening and sending the editor buffer.
export function insideStringOrComment(state, pos) {
  const node = syntaxTree(state).resolveInner(pos, -1);
  return node.name === "LineComment" ||
    (pos < node.to && (node.name === "StringLiteral" || node.name === "BlockComment"));
}

function foldDelimited(node, state) {
  const range = foldInside(node);
  if (!range || node.lastChild.type.isError) return null;
  return state.doc.lineAt(range.from).number < state.doc.lineAt(range.to).number ? range : null;
}

export const ucLanguage = LRLanguage.define({
  name: "uc",
  parser: parser.configure({
    props: [
      foldNodeProp.add({
        Block: foldDelimited,
        ModelBody: foldDelimited,
        ArrayLiteral: foldDelimited,
        BlockComment(node, state) {
          if (state.doc.lineAt(node.from).number === state.doc.lineAt(node.to).number) return null;
          return { from: node.from + 2, to: node.to - 2 };
        },
      }),
      indentNodeProp.add({
        Block: delimitedIndent({ closing: "}", align: false }),
        ModelBody: delimitedIndent({ closing: "}", align: false }),
        ArrayLiteral: delimitedIndent({ closing: "]", align: false }),
      }),
      styleTags({
        "ImportKeyword Export Fn ModelKeyword Let Var Return Break Continue If Else While For In": t.keyword,
        "Type/Identifier Model/Identifier": t.typeName,
        "ModelField/Identifier FieldSuffix/Identifier": t.propertyName,
        "True False": t.bool,
        "IntType FloatType BoolType StringType UnitType ArrayType": t.typeName,
        Identifier: t.variableName,
        "Integer Float": t.number,
        StringLiteral: t.string,
        LineComment: t.lineComment,
        BlockComment: t.blockComment,
        "AtApi AtFile AtFolder AtTarget AtTest": t.meta,
        "Arrow OrOr AndAnd EqualEqual BangEqual LessEqual GreaterEqual Less Greater Plus Minus Star Slash Percent Bang Assign": t.operator,
        "LParen RParen": t.paren,
        "LBracket RBracket": t.squareBracket,
        "LBrace RBrace": t.brace,
        "Colon Comma Semicolon Dot": t.separator,
      }),
    ],
  }),
  languageData: {
    indentOnInput: /^\s*[}\]]$/,
    commentTokens: {
      line: "//",
      block: { open: "/*", close: "*/" },
    },
  },
});

