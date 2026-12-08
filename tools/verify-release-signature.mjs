import { createHash, createPublicKey, verify } from "node:crypto";
import { createReadStream, readFileSync } from "node:fs";

// Tauri base64-wraps the standard minisign text files. Only the prehashed
// format emitted by the release signer is accepted here.
const [publicKeyFile, file, signatureFile] = process.argv.slice(2);
if (!signatureFile) {
  throw new Error("usage: verify-release-signature.mjs PUBLIC_KEY FILE SIGNATURE");
}
const lines = (path) =>
  Buffer.from(readFileSync(path, "utf8").trim(), "base64").toString("utf8").trimEnd().split(/\r?\n/);
const [, publicKey] = lines(publicKeyFile);
const [, signature, comment, globalSignature] = lines(signatureFile);
const key = Buffer.from(publicKey, "base64");
const sig = Buffer.from(signature, "base64");
const prefix = "trusted comment: ";
if (key.length !== 42 || key.toString("ascii", 0, 2) !== "Ed" ||
    sig.length !== 74 || sig.toString("ascii", 0, 2) !== "ED" ||
    !key.subarray(2, 10).equals(sig.subarray(2, 10)) || !comment?.startsWith(prefix)) {
  throw new Error("invalid minisign signature or key");
}
const pub = createPublicKey({
  key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]),
  format: "der",
  type: "spki",
});
const hash = createHash("blake2b512");
for await (const chunk of createReadStream(file)) hash.update(chunk);
const detached = sig.subarray(10);
if (!verify(null, hash.digest(), pub, detached) ||
    !verify(null, Buffer.concat([detached, Buffer.from(comment.slice(prefix.length))]),
      pub, Buffer.from(globalSignature, "base64"))) {
  throw new Error(`signature mismatch: ${file}`);
}
