const test = require('node:test');
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const path = require('node:path');

test('browser integration runtime uses isolated registry fixtures for selection, reinstall and owned cleanup', { skip: process.platform !== 'win32' }, () => {
  // PowerShell 7 only repairs PSModulePath for direct children, not those started through Node.
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => key.toUpperCase() !== 'PSMODULEPATH'));
  const result = spawnSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
    path.join(__dirname, 'browser-integration-fixture.ps1')], { encoding: 'utf8', timeout: 30000, windowsHide: true, env });
  assert.equal(result.status, 0, result.stderr || result.stdout);
  const report = JSON.parse(result.stdout);
  assert.equal(report.status, 'passed');
  assert.equal(report.qaRegistryRemoved, true);
  assert.ok(report.checks.length >= 12, report.checks);
});
