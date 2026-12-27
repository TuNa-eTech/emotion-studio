import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { manifest, names, verifyDownloads } from './publish.mjs';

const tag = 'v0.1.0';
const sha = data => 'sha256:' + createHash('sha256').update(data).digest('hex');
const assets = names(tag).map(({filename}) => ({
  name: filename, state: 'uploaded', size: filename.length, digest: sha(filename)
}));
const sums = assets.map(a => a.digest.slice(7) + '  ' + a.name + '\n').join('');
const github = { tag_name: tag, prerelease: false, assets: [...assets, { name: 'SHA256SUMS', digest: sha(sums) }] };

test('only the complete, checksummed release can reach the CMS', () => {
  assert.equal(manifest(tag, github).assets.length, 3);
  assert.throws(() => manifest('v0.1.1', github));
  assert.throws(() => manifest(tag, { ...github, assets: github.assets.slice(1) }));
  const changed = structuredClone(github);
  changed.assets[1].digest = sha('different');
  assert.throws(() => manifest(tag, changed));
});

test('public CMS downloads must match the original files, including bytes', async () => {
  const input = manifest(tag, github);
  const cms = { version: '0.1.0', status: 'published', channel: 'stable',
    assets: input.assets.map(({ platform, ...file }) => ({
      platform, file: { ...file, url: 'https://api.emotionstudio.dev/' + file.filename }
    })) };
  await verifyDownloads(input, cms, url => new Response(url.split('/').pop()));
  await assert.rejects(verifyDownloads(input, cms, () => new Response('wrong')));
  cms.assets.pop();
  await assert.rejects(verifyDownloads(input, cms, url => new Response(url.split('/').pop())));
});
