import { test } from 'node:test';
import assert from 'node:assert/strict';
import { copyFileSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';

test('only stable tags select all four packages for publishing', () => {
  const dir = mkdtempSync(join(tmpdir(), 'plan-'));
  try {
    const file = join(dir, 'out');
    const plan = tag => spawnSync('python3', ['.github/release/plan.py'], {
      env: { ...process.env, GITHUB_OUTPUT: file, TARGET: 'all', GITHUB_REF_TYPE: 'tag', GITHUB_REF_NAME: tag }
    });
    for (const tag of ['v1', 'v1.2.3-beta', 'v01.2.3', 'v1.0.0\nextra=yes']) {
      assert.notEqual(plan(tag).status, 0);
    }
    assert.equal(plan('v1.2.30').status, 0);
    const [matrix, version] = readFileSync(file, 'utf8').split('\n');
    assert.equal(version, 'version=1.2.30');
    assert.deepEqual(JSON.parse(matrix.slice(7)).include.map(x => x.platform).sort(),
      ['linux-x64', 'macos-arm64', 'macos-x64', 'windows-x64']);
    assert.equal(JSON.parse(matrix.slice(7)).include.find(p => p.platform === 'macos-x64').os, 'macos-15-intel');
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test('warming requires main and individual package selection never selects the other architecture', () => {
  const dir = mkdtempSync(join(tmpdir(), 'operation-'));
  try {
    const file = join(dir, 'out');
    const plan = (target, ref, event) => spawnSync('python3', ['.github/release/plan.py'], {
      env: { ...process.env, TARGET: target, GITHUB_EVENT_NAME: event, GITHUB_REF: ref,
        GITHUB_REF_TYPE: 'branch', GITHUB_OUTPUT: file }
    });
    assert.notEqual(plan('warm', 'refs/heads/other', 'workflow_dispatch').status, 0);
    assert.notEqual(plan('warm', 'refs/heads/main', 'push').status, 0);
    assert.notEqual(plan('intel-v0.1.0', 'refs/heads/main', 'workflow_dispatch').status, 0);
    assert.equal(plan('macos-x64', 'refs/heads/other', 'workflow_dispatch').status, 0);
    assert.equal(plan('warm', 'refs/heads/main', 'workflow_dispatch').status, 0);
    const entries = readFileSync(file, 'utf8').split('\n').filter(x => x.startsWith('matrix='))
      .map(x => JSON.parse(x.slice(7)).include.map(row => row.platform));
    assert.deepEqual(entries[0], ['macos-x64']);
    assert.equal(entries[1].length, 4);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test('version stamping updates workspace members without changing external dependencies', () => {
  const dir = mkdtempSync(join(tmpdir(), 'stamp-'));
  try {
    for (const file of ['Cargo.toml', 'Cargo.lock']) copyFileSync(file, join(dir, file));
    const result = spawnSync('python3', [join(process.cwd(), '.github/release/plan.py'), '--stamp', '1.23.45'], { cwd: dir });
    assert.equal(result.status, 0);
    assert.match(readFileSync(join(dir, 'Cargo.toml'), 'utf8'), /\[workspace.package\]\nversion = "1.23.45"/);
    const original = readFileSync('Cargo.lock', 'utf8').split('[[package]]');
    const stamped = readFileSync(join(dir, 'Cargo.lock'), 'utf8').split('[[package]]');
    assert.equal(original.length, stamped.length);
    stamped.forEach((entry, i) => {
      if (!entry.includes('source = ') && entry.includes('name = ')) assert.match(entry, /version = "1.23.45"/);
      else assert.equal(entry, original[i]);
    });
  } finally {
    rmSync(dir, { recursive: true });
  }
});
