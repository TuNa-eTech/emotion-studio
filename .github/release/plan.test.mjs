import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';

test('only stable tags select all three packages for publishing', () => {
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
      ['linux-x64', 'macos-arm64', 'windows-x64']);
  } finally {
    rmSync(dir, { recursive: true });
  }
});
