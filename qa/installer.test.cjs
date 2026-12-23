const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const source = fs.readFileSync(path.join(__dirname, '../installer/rdm.iss'), 'utf8');

test('installer ships exactly the video binaries verified by the engine', () => {
  const hashes = fs.readFileSync(path.join(__dirname, '../installer/video-tools.sha256'), 'utf8');
  const names = hashes.trim().split(/\r?\n/).map(line => {
    assert.match(line, /^[0-9a-f]{64} [\w-]+\.(exe|dll)$/);
    return line.split(' ')[1];
  });
  const shipped = [...source.matchAll(/^Source: "[^"\n]*\\video-tools\\([^"\n]+\.(?:exe|dll))"/gm)].map(m => m[1]);
  assert.deepEqual(shipped.sort(), names.sort());
  assert.ok(names.includes('qjs.exe') && !names.includes('node.exe'));
  assert.match(source, /node\.exe"; Check: OldNodeFile/);
});

test('installer keeps product shortcut and removes obsolete Chrome shortcut on upgrade', () => {
  assert.match(source, /Name: "\{group\}\\RDM - Reverse Download Manager"; Filename: "\{app\}\\rdm-gui.exe"/);
  assert.match(source, /Type: files; Name: "\{group\}\\Reverse Download Manager.lnk"/);
  assert.doesNotMatch(source, /Name: "\{group\}\\Daftarkan Chrome";/);
  assert.match(source, /Type: files; Name: "\{group\}\\Daftarkan Chrome.lnk"/);
});

test('uninstaller remains discoverable and requests graceful shutdown without deleting user data', () => {
  assert.match(source, /Uninstallable=yes/);
  assert.match(source, /UninstallDisplayName=RDM - Reverse Download Manager/);
  assert.match(source, /Name: "\{group\}\\Uninstall RDM - Reverse Download Manager"; Filename: "\{uninstallexe\}"/);
  assert.match(source, /\[UninstallRun\][\s\S]*Parameters: "exit"/);
  assert.doesNotMatch(source, /\[UninstallDelete\]/);
  assert.doesNotMatch(source, /NativeMessagingHosts\\(?!com\.rdm)/);
});

test('installer includes local extension and explicit Chrome registration helper', () => {
  const shipped = [...source.matchAll(/^Source: "\.\.\\(\w+)-extension\\\*"; DestDir: "\{app\}\\Ekstensi Browser\\(\w+)"; Excludes: "\*\.test\.\*,README\.md"; Flags: ignoreversion recursesubdirs/gm)];
  assert.deepEqual(shipped.map(match => [match[2], match[1]]), [['Chrome', 'browser'], ['Edge', 'browser'], ['Brave', 'browser'], ['Firefox', 'firefox']]);
  for (const old of ['browser-extension', 'firefox-extension']) {
    assert.ok(source.includes(`DestDir: "{app}\\${old}"; Check: DirExists(ExpandConstant('{app}\\${old}'))`), `${old} is only updated where it already exists`);
  }
  assert.match(source, /Source: "register-chrome\.ps1"; DestDir: "\{app\}\\browser-host"/);
  assert.match(source, /Name: "\{group\}\\Hubungkan Chrome \(manual\)"/);
  const run = source.split('[Run]')[1].split('[UninstallRun]')[0];
  assert.match(run, /register-chrome\.ps1.*-Automatic/);
  assert.match(run, /register-firefox\.ps1/);
  const key = Buffer.from(require('../browser-extension/manifest.json').key, 'base64');
  const id = require('node:crypto').createHash('sha256').update(key).digest('hex').slice(0, 32)
    .replace(/./g, x => String.fromCharCode(97 + parseInt(x, 16)));
  assert.ok(fs.readFileSync(path.join(__dirname, '../installer/browser-integration-core.ps1'), 'utf8').includes(`BundledChromeId = '${id}'`));
});
