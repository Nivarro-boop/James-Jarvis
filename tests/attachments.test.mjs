import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_ATTACHMENTS_PER_MESSAGE, MAX_TOTAL_EXTRACTED_BYTES, attachmentCountProblem, attachmentDetail, attachmentTotalProblem,
  detectAttachmentKind, extractedBytes, formatFileSize, localRoutePreview, utf8Length, validateAttachmentFile,
} from "../src/attachmentLogic.ts";

test("file kinds follow the extension, case-insensitive", () => {
  assert.equal(detectAttachmentKind("Angebot.PDF"), "pdf");
  assert.equal(detectAttachmentKind("foto.jpg"), "jpeg");
  assert.equal(detectAttachmentKind("tabelle.xlsx"), "xlsx");
  assert.equal(detectAttachmentKind("archiv.zip"), null);
  assert.equal(detectAttachmentKind("ohne-endung"), null);
  assert.equal(detectAttachmentKind("punkt."), null);
});

test("files are checked for format, emptiness and size", () => {
  assert.match(validateAttachmentFile("archiv.zip", 10), /nicht unterstützt/);
  assert.match(validateAttachmentFile("leer.txt", 0), /leer/);
  assert.match(validateAttachmentFile("bild.png", 9 * 1024 * 1024), /zu groß/);
  assert.equal(validateAttachmentFile("bericht.pdf", 9 * 1024 * 1024), null);
  assert.match(validateAttachmentFile("bericht.pdf", 21 * 1024 * 1024), /Maximal erlaubt sind 20 MiB/);
});

test("sizes read naturally in German", () => {
  assert.equal(formatFileSize(512), "512 B");
  assert.equal(formatFileSize(2048), "2 KB");
  assert.equal(formatFileSize(1.5 * 1024 * 1024), "1,5 MiB");
});

test("limits match the desktop app", () => {
  assert.equal(attachmentCountProblem(0, MAX_ATTACHMENTS_PER_MESSAGE), null);
  assert.match(attachmentCountProblem(MAX_ATTACHMENTS_PER_MESSAGE, 1), /Höchstens 8/);
  // Umlaute zählen wie in Rust als zwei Bytes.
  assert.equal(utf8Length("ä"), 2);
  assert.equal(extractedBytes([{ text: "ab" }, { text: "ü" }]), 4);
  assert.equal(attachmentTotalProblem([{ text: "x".repeat(MAX_TOTAL_EXTRACTED_BYTES) }]), null);
  assert.match(attachmentTotalProblem([{ text: "x".repeat(MAX_TOTAL_EXTRACTED_BYTES) }, { text: "y" }]), /zu groß/);
});

test("detail line names OCR and truncation", () => {
  assert.equal(attachmentDetail({ location_hint: "3 Seiten", ocr_used: false }), "3 Seiten");
  assert.equal(attachmentDetail({ location_hint: "PNG", ocr_used: true, truncated: true }), "PNG · per OCR · gekürzt");
  assert.equal(attachmentDetail({ location_hint: "2 Seiten · OCR", ocr_used: true }), "2 Seiten · OCR");
});

test("route preview warns before attachments leave the PC", () => {
  const secrets = { chatgpt: true };
  const auto = { provider: "ollama", auto_cloud: "chatgpt", models: { ollama: "qwen", chatgpt: "gpt-5" } };
  assert.equal(localRoutePreview(auto, secrets, "Was steht drin?", 0).cloud, false);
  const big = localRoutePreview(auto, secrets, "Was steht drin?", 5000);
  assert.equal(big.cloud, true);
  assert.equal(big.reason, "Automatik · Dateianhänge");
  // Cloud nicht bereit: bleibt lokal.
  assert.equal(localRoutePreview(auto, {}, "Was steht drin?", 5000).cloud, false);
  assert.equal(localRoutePreview({ provider: "anthropic", models: {} }, {}, "hi", 0).cloud, true);
  assert.equal(localRoutePreview({ provider: "mock" }, {}, "hi", 99999).cloud, false);
});
