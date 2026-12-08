import { createHash } from "node:crypto";
import { copyFileSync, lstatSync, mkdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { gunzipSync } from "node:zlib";

const [source, releaseFile, output] = process.argv.slice(2);
const suite = "dists/stable";
const index = "main/binary-amd64/Packages";
const verify = (condition, message) => {
  if (!condition) throw new Error(message);
};
function path(name) {
  let entry = source;
  for (const part of name.split("/")) {
    entry = join(entry, part);
    verify(!lstatSync(entry).isSymbolicLink(), `snapshot contains a link: ${name}`);
  }
  verify(lstatSync(entry).isFile(), `snapshot is not a regular file: ${name}`);
  return entry;
}
function checked(name, hash, size) {
  const data = readFileSync(path(name));
  verify(String(data.length) === size &&
    createHash("sha256").update(data).digest("hex") === hash, `snapshot hash or size mismatch: ${name}`);
  return data;
}
function field(text, name) {
  const matches = [...text.matchAll(new RegExp(`^${name}: (.+)$`, "gm"))];
  verify(matches.length === 1, `expected exactly one ${name} field`);
  return matches[0][1];
}

const release = readFileSync(releaseFile, "utf8");
const date = Date.parse(field(release, "Date"));
const expires = Date.parse(field(release, "Valid-Until"));
const now = Date.now();
verify(date <= now + 10 * 60_000 && expires > now && expires > date, "APT metadata is expired or invalid");
verify(field(release, "Suite") === "stable" && field(release, "Codename") === "stable", "expected the stable suite");
const hashes = /^SHA256:\r?\n((?:[ \t]+[^\n]+\n)+)/m.exec(release)?.[1];
verify(hashes, "missing SHA256 hashes in Release");
const entries = hashes.trim().split(/\r?\n/).map(line => line.trim().split(/\s+/));
function checkIndex(name) {
  const matches = entries.filter(parts => parts[2] === name);
  verify(matches.length === 1, `expected one signed checksum for ${name}`);
  return checked(`${suite}/${name}`, ...matches[0].slice(0, 2));
}
const packages = checkIndex(index);
verify(gunzipSync(checkIndex(`${index}.gz`)).equals(packages), "compressed index differs from Packages");

const files = new Set([`${suite}/InRelease`, `${suite}/${index}`, `${suite}/${index}.gz`,
  "pmca-re-reloaded-archive-keyring.gpg"]);
const stanzas = packages.toString("utf8").trim().split(/\r?\n\r?\n/);
for (const stanza of stanzas) {
  const version = field(stanza, "Version");
  verify(/^[0-9]+\.[0-9]+\.[0-9]+$/.test(version) &&
    field(stanza, "Package") === "pmca-re-reloaded" &&
    field(stanza, "Architecture") === "amd64", "unexpected package identity");
  const name = `pool/main/p/pmca-re-reloaded/pmca-re-reloaded_${version}_amd64.deb`;
  verify(field(stanza, "Filename") === name && !files.has(name), `invalid or duplicate package path: ${name}`);
  checked(name, field(stanza, "SHA256"), field(stanza, "Size"));
  files.add(name);
}
mkdirSync(output);
for (const name of files) {
  const dest = join(output, name);
  mkdirSync(dirname(dest), { recursive: true });
  copyFileSync(path(name), dest);
}
copyFileSync(releaseFile, join(output, suite, "Release"));
