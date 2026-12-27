import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { manifest, names, sync, verifyDownloads } from './publish.mjs';

const tag = 'v0.1.1';
const sha = data => 'sha256:' + createHash('sha256').update(data).digest('hex');
const assets = names(tag).map(({filename}) => ({
  name: filename, state: 'uploaded', size: filename.length, digest: sha(filename)
}));
const sums = assets.map(a => a.digest.slice(7) + '  ' + a.name + '\n').join('');
const github = { tag_name: tag, prerelease: false, assets: [...assets, { name: 'SHA256SUMS', digest: sha(sums) }] };

test('only the complete, checksummed release can reach the CMS', () => {
  assert.equal(manifest(tag, github).assets.length, 4);
  assert.equal(manifest(tag, github).assets.at(-1).filename, 'Emotion-Studio-0.1.1-macos-x64.dmg');
  assert.throws(() => manifest(tag, { ...github, assets: github.assets.filter(a => !a.name.endsWith('-macos-x64.dmg')) }));
  assert.throws(() => manifest('v0.1.2', github));
  assert.throws(() => manifest(tag, { ...github, assets: github.assets.slice(1) }));
  const changed = structuredClone(github);
  changed.assets[1].digest = sha('different');
  assert.throws(() => manifest(tag, changed));
});

test('publish the Windows installer and reject the old portable ZIP in its place', () => {
  const setup = 'Emotion-Studio-0.1.1-windows-x64.exe';
  assert.equal(names(tag).find(a => a.platform === 'windows-x64').filename, setup);
  const portable = structuredClone(github);
  portable.assets.find(a => a.name === setup).name = setup.replace('.exe', '.zip');
  assert.throws(() => manifest(tag, portable), /windows-x64\.exe/);
});

test('publish exactly one Ubuntu installer for Linux x64', () => {
  const files = manifest(tag, github).assets.filter(a => a.platform === 'linux-x64');
  assert.deepEqual(files.map(f => f.filename), ['Emotion-Studio-0.1.1-linux-x64.deb']);
});

test('public CMS downloads must match the original files, including bytes', async () => {
  const input = manifest(tag, github);
  const cms = { version: '0.1.1', status: 'published', channel: 'stable',
    assets: input.assets.map(({ platform, ...file }) => ({
      platform, file: { ...file, url: 'https://api.emotionstudio.dev/' + file.filename }
    })) };
  await verifyDownloads(input, cms, url => new Response(url.split('/').pop()));
  await assert.rejects(verifyDownloads(input, cms, () => new Response('wrong')));
  cms.assets.pop();
  await assert.rejects(verifyDownloads(input, cms, url => new Response(url.split('/').pop())));
});

test('retry the exact manifest after a disconnect or temporary error, stop on conflicts', async () => {
  const input = manifest(tag, github);
  let issued = 0;
  const authorize = () => 'test-' + ++issued;
  const request = async (url, options) => {
    if (!options.body) return new Response(url.split('/').pop());
    assert.deepEqual(JSON.parse(options.body), input);
    assert.equal(options.headers.Authorization, 'Bearer test-' + issued);
    if (issued === 1) throw new TypeError('disconnect', { cause: new Error() });
    if (issued === 2) return new Response('retry', { status: 503 });
    return Response.json({ version: '0.1.1', status: 'published', channel: 'stable',
      assets: input.assets.map(({ platform, ...file }) => ({
        platform, file: { ...file, url: 'https://api.emotionstudio.dev/' + file.filename }
      })) });
  };
  await sync(input, authorize, request, () => {});
  assert.equal(issued, 3);
  await assert.rejects(sync(input, authorize, () => new Response('conflict', { status: 409 }), () => {}));
  assert.equal(issued, 4);
});
