import { formatJson } from "./format.mjs";
import { tao } from "./sdk.js";

const DRAFT_KEY = "draft";

const inputEl = document.getElementById("input");
const outputEl = document.getElementById("output");
const statusEl = document.getElementById("status");
const inputMetaEl = document.getElementById("input-meta");
const outputMetaEl = document.getElementById("output-meta");

let currentMode = "pretty";
let lastValidOutput = "";
let saveTimer;

function formatByteLength(text) {
  const bytes = new TextEncoder().encode(text).byteLength;
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

function setStatus(text, isError = false) {
  statusEl.textContent = text;
  statusEl.classList.toggle("is-error", isError);
}

function scheduleDraftSave(raw) {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    if (!raw.trim()) {
      void tao.storage.remove(DRAFT_KEY).catch(() => {});
    } else {
      void tao.storage.set(DRAFT_KEY, raw).catch(() => {});
    }
  }, 180);
}

function transform(mode = currentMode, persist = true) {
  currentMode = mode;
  const raw = inputEl.value;
  inputMetaEl.textContent = formatByteLength(raw);

  if (!raw.trim()) {
    lastValidOutput = "";
    outputEl.textContent = "";
    outputEl.classList.remove("is-error");
    outputMetaEl.textContent = mode === "minify" ? "单行压缩" : "2 空格缩进";
    setStatus("等待输入");
    if (persist) scheduleDraftSave("");
    return;
  }

  try {
    const formatted = formatJson(raw, mode);
    lastValidOutput = formatted;
    outputEl.textContent = formatted;
    outputEl.classList.remove("is-error");
    const lines = formatted.split("\n").length;
    outputMetaEl.textContent = `${lines} 行 · ${formatByteLength(formatted)}`;
    setStatus(mode === "minify" ? "已压缩" : "已格式化");
    if (persist) scheduleDraftSave(raw);
  } catch (error) {
    lastValidOutput = "";
    outputEl.textContent =
      error instanceof Error ? error.message : String(error);
    outputEl.classList.add("is-error");
    const syntaxError = error instanceof SyntaxError;
    outputMetaEl.textContent = syntaxError ? "语法错误" : "格式化失败";
    setStatus(syntaxError ? "JSON 语法无效" : "无法生成预览", true);
  }
}

async function pasteFromClipboard() {
  try {
    const clip = await tao.clipboard.readText();
    if (!clip || !clip.trim()) {
      await tao.ui.toast("剪贴板中没有可用文本");
      return;
    }
    inputEl.value = clip;
    transform("pretty", true);
    await tao.ui.toast("已从剪贴板导入");
  } catch (error) {
    setStatus(error instanceof Error ? error.message : String(error), true);
  }
}

async function copyResult() {
  if (!lastValidOutput) {
    await tao.ui.toast("当前没有可复制的有效 JSON");
    return;
  }
  try {
    await tao.clipboard.writeText(lastValidOutput);
    await tao.ui.toast("已复制到剪贴板");
  } catch (error) {
    setStatus(error instanceof Error ? error.message : String(error), true);
  }
}

function clearAll() {
  inputEl.value = "";
  transform(currentMode, true);
  inputEl.focus();
}

document
  .getElementById("btn-format")
  .addEventListener("click", () => transform("pretty", true));
document
  .getElementById("btn-minify")
  .addEventListener("click", () => transform("minify", true));
document
  .getElementById("btn-paste")
  .addEventListener("click", () => void pasteFromClipboard());
document
  .getElementById("btn-copy")
  .addEventListener("click", () => void copyResult());
document.getElementById("btn-clear").addEventListener("click", clearAll);

inputEl.addEventListener("input", () => transform(currentMode, true));

window.addEventListener("keydown", (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
    event.preventDefault();
    transform(event.shiftKey ? "minify" : "pretty", true);
  }
});

transform("pretty", false);
inputEl.focus();

void (async () => {
  const ctx = await tao.ready();
  if (ctx.initialQuery && ctx.initialQuery.trim()) {
    inputEl.value = ctx.initialQuery;
    transform("pretty", true);
    return;
  }
  const saved = await tao.storage.get(DRAFT_KEY);
  if (typeof saved === "string" && saved.trim()) {
    inputEl.value = saved;
    transform("pretty", false);
  }
})();
