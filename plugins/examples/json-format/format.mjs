// Use the parser for syntax errors only. Formatting the original tokens keeps
// exact numbers, string escapes, key order and duplicate object members.
export function formatJson(raw, mode = "pretty") {
  JSON.parse(raw);
  const compact = mode === "minify";
  let depth = 0;
  // Repeated indentation can grow quadratically for deeply nested input.
  // Keep compact output available even when a preview would be too large.
  let indentBudget = 8 * 1024 * 1024;
  const newline = () => {
    if (compact) return "";
    indentBudget -= depth * 2;
    if (indentBudget < 0) {
      throw new RangeError("缩进生成的空格过多，请改用单行压缩");
    }
    return "\n" + "  ".repeat(depth);
  };
  return raw.replace(/"(?:[^"\\]|\\.)*"|\{\s*\}|\[\s*\]|\s+|[{}\[\],:]/g, (token) => {
    switch (token[0]) {
      case '"':
        return token;
      case "{":
      case "[":
        if (token.length > 1) return token[0] + token.at(-1);
        depth++;
        return token + newline();
      case "}":
      case "]":
        depth--;
        return newline() + token;
      case ",":
        return "," + newline();
      case ":":
        return compact ? ":" : ": ";
      default:
        return "";
    }
  });
}
