// Builds dist/skinkiln-<version>-windows-x64.zip: the app, its installer and every licence text.
// Run after `cargo build --release --locked`: node scripts/package.mjs
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const target = 'x86_64-pc-windows-msvc', root = join(import.meta.dirname, '..');
const run = (program, ...args) => execFileSync(program, args, { cwd: root, encoding: 'utf8', maxBuffer: 1e8 });
const metadata = JSON.parse(run('cargo', 'metadata', '--locked', '--format-version', '1', '--filter-platform', target));
const { version } = metadata.packages.find(p => p.name === 'skinkiln' && !p.source);

const dist = join(root, 'dist'), folder = join(dist, 'skinkiln');
rmSync(dist, { recursive: true, force: true });
for (const d of ['models', 'licenses']) mkdirSync(join(folder, d), { recursive: true });
copyFileSync(join(root, 'target/release/skinkiln.exe'), join(folder, 'skinkiln.exe'));
for (const f of ['setup.cmd', 'setup.ps1', 'LICENSE', 'THIRD_PARTY_NOTICES.md', 'models/empty-prompt.npy', 'licenses/webview2.txt'])
  copyFileSync(join(root, f), join(folder, f));
// Command files need Windows line endings.
writeFileSync(join(folder, 'setup.cmd'), readFileSync(join(folder, 'setup.cmd'), 'utf8').replace(/\r?\n/g, '\r\n'));

// Crates linked into the exe, with the licence files they ship.
const used = new Set(run('cargo', 'tree', '--locked', '--target', target, '-e', 'normal', '--prefix', 'none', '--format', '{p}')
  .split('\n').map(l => l.match(/^(\S+) v(\S+)/)).filter(Boolean).map(m => `${m[1]} ${m[2]}`));
const parts = [];
for (const p of metadata.packages.filter(p => p.source && used.has(`${p.name} ${p.version}`))) {
  const source = dirname(p.manifest_path);
  const files = readdirSync(source).filter(f => /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(f) && /^[^.]*(\.(txt|md))?$/i.test(f));
  if (!files.length && !p.name.startsWith('webview2-com')) throw new Error(`no licence text for ${p.name} ${p.version}`);
  const texts = files.length ? files.map(f => `--- ${f}\n\n${readFileSync(join(source, f), 'utf8').trim()}`) : ['See webview2.txt.'];
  parts.push(`${'='.repeat(70)}\n${p.name} ${p.version} (${p.license})\n${p.repository ?? ''}\n\n${texts.join('\n\n')}\n`);
}
writeFileSync(join(folder, 'licenses/rust-crates.txt'), parts.join('\n').replace(/\r\n/g, '\n'));
const std = join(run('rustc', '--print', 'sysroot').trim(), 'share/doc/rust/COPYRIGHT-library.html');
if (!existsSync(std)) throw new Error('licence texts of the Rust standard library not found');
copyFileSync(std, join(folder, 'licenses/rust-standard-library.html'));

writeFileSync(join(folder, 'README.txt'), `Skinkiln ${version}
Turns a photo into a 64x64 skin for Minecraft, on your own PC.

1. Extract the whole zip.
2. Double-click setup.cmd, once. It downloads 2.8 GB next to the app.
3. Open skinkiln.exe.

You need Windows 10 or 11 (64-bit) and a graphics card with Vulkan and about 5 GB of free video memory.
WebView2 and the Visual C++ runtime, from Microsoft, are also needed. Skinkiln tells you if one is missing.
To remove Skinkiln, delete its folder, and skinkiln-webview in your %TEMP% folder.

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.

Published by TW9pdev. Contact: skinkiln.hypertext461@passmail.net
Licence: GNU AGPL-3.0 (LICENSE). Other licences: THIRD_PARTY_NOTICES.md and licenses.
Source code of this version: https://github.com/TW9pdev/skinkiln/tree/v${version}
`.replace(/\n/g, '\r\n'));

const zip = `skinkiln-${version}-windows-x64.zip`;
// The tar of Windows writes zip files.
execFileSync(join(process.env.SystemRoot, 'System32/tar.exe'), ['-a', '-c', '-f', zip, 'skinkiln'], { cwd: dist });
console.log(`dist/${zip}: ${parts.length} crates`);
