import * as monaco from "monaco-editor";

import editorWorker from "monaco-editor/esm/vs/editor/editor.worker?worker";
import jsonWorker from "monaco-editor/esm/vs/language/json/json.worker?worker";
import cssWorker from "monaco-editor/esm/vs/language/css/css.worker?worker";
import htmlWorker from "monaco-editor/esm/vs/language/html/html.worker?worker";
import tsWorker from "monaco-editor/esm/vs/language/typescript/ts.worker?worker";

// Configure Monaco workers using Vite's ?worker import syntax
self.MonacoEnvironment = {
  getWorker(_: unknown, label: string) {
    switch (label) {
      case "json":
        return new jsonWorker();
      case "css":
      case "scss":
      case "less":
        return new cssWorker();
      case "html":
      case "handlebars":
      case "razor":
        return new htmlWorker();
      case "typescript":
      case "javascript":
        return new tsWorker();
      default:
        return new editorWorker();
    }
  },
};

let makoRegistered = false;

function registerMakoLanguage() {
  if (makoRegistered) return;
  makoRegistered = true;

  monaco.languages.register({
    id: "mako",
    extensions: [".mako"],
    aliases: ["Mako", "mako"],
  });

  monaco.languages.setLanguageConfiguration("mako", {
    comments: {
      lineComment: "//",
    },
    brackets: [
      ["[", "]"],
      ["(", ")"],
    ],
    autoClosingPairs: [
      { open: "[", close: "]" },
      { open: '"', close: '"', notIn: ["string"] },
    ],
    surroundingPairs: [
      { open: "[", close: "]" },
      { open: '"', close: '"' },
    ],
    indentationRules: {
      increaseIndentPattern:
        /^\s*(?:(?:export\s+)?(?:gpu\s+)?task|record|choice|table|effect|test|bench|if|else|match|select|while|(?:parallel\s+)?each)\b.*:\s*(?:\/\/.*)?$/,
      decreaseIndentPattern: /^\s*(?:else)\b/,
    },
  });

  monaco.languages.setMonarchTokensProvider("mako", {
    defaultToken: "",
    tokenPostfix: ".mako",
    keywords: [
      "use",
      "record",
      "choice",
      "const",
      "comptime",
      "table",
      "effect",
      "export",
      "gpu",
      "task",
      "test",
      "bench",
      "iterations",
      "as",
      "var",
      "of",
      "if",
      "else",
      "match",
      "defer",
      "spawn",
      "select",
      "while",
      "parallel",
      "each",
      "in",
      "then",
      "return",
      "fail",
      "try",
      "or",
      "not",
      "is",
      "isnt",
      "mod",
      "assert",
      "say",
      "with",
    ],
    contractKeywords: ["noalloc", "takes", "needs", "fails", "gives", "requires", "ensures"],
    typeKeywords: [
      "Int",
      "Int32",
      "Int8",
      "Int4",
      "Byte",
      "Float",
      "Float32",
      "Half",
      "BFloat16",
      "FP8",
      "Bool",
      "Text",
      "Void",
      "Array",
      "Slice",
      "List",
      "Buffer",
      "Channel",
      "Type",
    ],
    builtinEffects: [
      "Clock",
      "Gpu",
      "Metal",
      "Tensor",
      "Net",
      "Str",
      "Arena",
      "Mmio",
      "Cluster",
      "Async",
    ],
    booleans: ["true", "false"],
    tokenizer: {
      root: [
        [/\/\/.*$/, "comment"],
        [/"([^"\\]|\\.)*"/, "string"],
        [/\b\d+\.\d+\b/, "number.float"],
        [/\b\d+\b/, "number"],
        [
          /[A-Za-z_][A-Za-z0-9_]*/,
          {
            cases: {
              "@contractKeywords": "annotation",
              "@keywords": "keyword",
              "@typeKeywords": "type",
              "@builtinEffects": "type.identifier",
              "@booleans": "constant.language",
              "@default": "identifier",
            },
          },
        ],
        [/[&+\-*/<>:,=.]/, "operator"],
        [/[\[\]]/, "@brackets"],
      ],
    },
  });
}

export function configureMonaco() {
  registerMakoLanguage();

  // Additional Monaco configuration can go here
  monaco.languages.typescript.typescriptDefaults.setDiagnosticsOptions({
    noSemanticValidation: false,
    noSyntaxValidation: false,
  });

  monaco.languages.typescript.typescriptDefaults.setCompilerOptions({
    target: monaco.languages.typescript.ScriptTarget.ESNext,
    module: monaco.languages.typescript.ModuleKind.ESNext,
    moduleResolution: monaco.languages.typescript.ModuleResolutionKind.NodeJs,
    jsx: monaco.languages.typescript.JsxEmit.Preserve,
    allowJs: true,
    strict: true,
    esModuleInterop: true,
  });
}
