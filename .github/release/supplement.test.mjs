import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { names } from './publish.mjs';
import { inspect } from './supplement.mjs';

test('the v0.1.0 supplement preserves all original assets and supports retry after either upload', () => {
  const tag = 'v0.1.0';
  const digest = text => 'sha256:' + createHash('sha256').update(text).digest('hex');
  const assets = names(tag).map(({ filename }) => ({
    name: filename, state: 'uploaded', digest: digest(filename), size: filename.length
  }));
  const intel = assets.pop();
  const release = { tag_name: tag, draft: false, prerelease: false, assets };
  assert.throws(() => inspect(release));
  const sum = a => a.digest.slice(7) + '  ' + a.name + '\n';
  assets.push({ name: 'SHA256SUMS', digest: digest(assets.map(sum).join('')) });
  assert.deepEqual(inspect(release), {});
  assets.push(intel);
  assert.equal(inspect(release).complete, false);
  assets.push({ name: intel.name + '.sha256', digest: digest(sum(intel)) });
  assert.equal(inspect(release).complete, true);
  assert.equal(inspect(release).asset.platform, 'macos-x64');
  assets[0].digest = digest('changed');
  assert.throws(() => inspect(release));
});
