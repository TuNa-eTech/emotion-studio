import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { setTimeout as sleep } from 'node:timers/promises';

const repo = 'TuNa-eTech/emotion-studio';
const cms = 'https://api.emotionstudio.dev';
const formats = { 'macos-arm64': '.dmg', 'windows-x64': '.exe', 'linux-x64': '.deb', 'macos-x64': '.dmg' };
const gh = (...args) => execFileSync('gh', [...args, '--repo', repo], { encoding: 'utf8' }).trim();

function checkRef(tag) {
  const remote = execFileSync('gh', ['api', 'repos/' + repo + '/commits/' + tag, '--jq', '.sha'], { encoding: 'utf8' });
  const local = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' });
  assert.equal(remote.trim(), local.trim(), 'The release tag moved after the build started');
}

export function names(tag) {
  assert.match(tag, /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  return Object.entries(formats).map(([platform, ext]) => ({
    platform, filename: 'Emotion-Studio-' + tag.slice(1) + '-' + platform + ext
  }));
}

// Downloaded by the app when a project has Rust scenes. The app has the hash of its own engine,
// so neither SHA256SUMS nor the CMS lists them.
export function engines(tag) {
  names(tag);
  return ['macos-arm64', 'macos-x64'].map(platform => 'Emotion-Studio-Engine-' + tag.slice(1) + '-' + platform + '.tar.xz');
}

export function checkEngines(tag, release, packed) {
  for (const filename of engines(tag)) {
    const asset = release.assets.find(a => a.name === filename);
    assert.equal(asset?.state, 'uploaded', filename);
    // A rerun after publication rebuilt them. The public ones belong to the public apps.
    if (packed) assert.equal(asset.digest, 'sha256:' + packed[filename], filename);
  }
}

async function hash(stream) {
  const digest = createHash('sha256');
  let size = 0;
  for await (const chunk of stream) {
    size += chunk.length;
    digest.update(chunk);
  }
  assert(size > 0, 'Empty file');
  return { size, sha256: digest.digest('hex') };
}

function sums(assets) {
  return assets.map(a => a.sha256 + '  ' + a.filename + '\n').join('');
}

// Rerunning publication uses the exact first public binaries, even if a rebuild
// produced different timestamps. Never replace a published file.
export function manifest(tag, release) {
  assert.equal(release.tag_name, tag);
  assert.equal(release.prerelease, false);
  const assets = names(tag).map(({ platform, filename }) => {
    const asset = release.assets.find(a => a.name === filename);
    assert.equal(asset?.state, 'uploaded', filename);
    assert.match(asset.digest, /^sha256:[a-f0-9]{64}$/);
    assert(Number.isSafeInteger(asset.size) && asset.size > 0);
    return { platform, filename, size: asset.size, sha256: asset.digest.slice(7) };
  });
  const checksum = release.assets.find(a => a.name === 'SHA256SUMS');
  assert.equal(checksum?.digest, 'sha256:' + createHash('sha256').update(sums(assets)).digest('hex'));
  return { tag, changelog: release.body ?? '', assets };
}

async function publish(tag) {
  checkRef(tag);
  const title = 'Emotion Studio ' + tag;
  const notes = 'docs/releases/' + tag + '.md';
  let existing;
  try {
    existing = JSON.parse(gh('release', 'view', tag, '--json', 'isDraft,databaseId,name'));
  } catch (e) {
    if (!/release not found/i.test(String(e.stderr))) throw e;
  }
  if (!existing) {
    const description = existsSync(notes)
      ? readFileSync(notes, 'utf8')
      : title + '\n\nBản chưa ký cho Mac Apple Silicon, Mac Intel, Windows x64 và Ubuntu 24.04 x64. Xem hướng dẫn cài đặt và mã SHA-256 trên https://emotionstudio.dev/.';
    gh('release', 'create', tag, '--draft', '--verify-tag', '--title', title, '--notes', description);
    existing = JSON.parse(gh('release', 'view', tag, '--json', 'isDraft,databaseId,name'));
  }
  const metadata = () => JSON.parse(execFileSync('gh',
    ['api', 'repos/' + repo + '/releases/' + existing.databaseId], { encoding: 'utf8' }));
  if (existing.isDraft) {
    assert.equal(existing.name, title, 'Unexpected draft title');
    const assets = [];
    for (const item of names(tag)) {
      const file = createReadStream('packages/' + item.filename);
      assets.push({ ...item, ...await hash(file) });
    }
    const packed = {};
    for (const filename of engines(tag)) {
      packed[filename] = (await hash(createReadStream('packages/' + filename))).sha256;
    }
    writeFileSync('packages/SHA256SUMS', sums(assets));
    assert.equal(metadata().draft, true, 'Draft published outside the workflow');
    gh('release', 'upload', tag, '--clobber', ...assets.map(a => 'packages/' + a.filename),
      ...engines(tag).map(name => 'packages/' + name), 'packages/SHA256SUMS');
    const uploaded = metadata();
    assert.deepEqual(manifest(tag, uploaded).assets, assets);
    checkEngines(tag, uploaded, packed);
    checkRef(tag);
    gh('release', 'edit', tag, '--draft=false');
  }
  const publicRelease = metadata();
  assert.equal(publicRelease.draft, false);
  checkEngines(tag, publicRelease);
  console.log(publicRelease.html_url);
  return manifest(tag, publicRelease);
}

async function token() {
  const url = new URL(process.env.ACTIONS_ID_TOKEN_REQUEST_URL);
  url.searchParams.set('audience', cms + '/releases');
  const response = await fetch(url, {
    headers: { Authorization: 'Bearer ' + process.env.ACTIONS_ID_TOKEN_REQUEST_TOKEN },
    redirect: 'error'
  });
  assert(response.ok, 'GitHub OIDC unavailable');
  const { value } = await response.json();
  assert(value, 'Missing GitHub token');
  console.log('::add-mask::' + value);
  return value;
}

export async function verifyDownloads(input, release, download = fetch) {
  assert.equal(release.version, input.tag.slice(1));
  assert.equal(release.channel, 'stable');
  assert.equal(release.status, 'published');
  for (const asset of input.assets) {
    const file = release.assets.find(a => a.platform === asset.platform)?.file;
    const { filename, sha256, size } = asset;
    assert.equal(file?.filename, filename);
    assert.equal(file.size, size);
    assert.equal(file.sha256, sha256);
    assert.equal(new URL(file.url).origin, cms);
    const res = await download(file.url, { redirect: 'error' });
    assert.equal(res.status, 200);
    assert.deepEqual(await hash(res.body), { size, sha256 });
    console.log('Verified', filename, sha256);
  }
}

// Publication is idempotent. A network disconnect may happen after the D1
// commit, so retry the identical manifest with fresh OIDC credentials.
export async function sync(input, authorize = token, request = fetch, pause = sleep) {
  for (const wait of [0, 5000, 15000, 30000, 60000]) {
    await pause(wait);
    try {
      const res = await request(cms + '/v1/apps/emotion-studio/github-release', {
        method: 'POST', redirect: 'error', headers: {
          Authorization: 'Bearer ' + await authorize(), 'Content-Type': 'application/json'
        }, body: JSON.stringify(input)
      });
      if (res.ok) {
        await verifyDownloads(input, await res.json(), request);
        return;
      }
      console.warn('CMS HTTP', res.status, (await res.text()).slice(0, 400));
      if (res.status < 500 && res.status !== 429) break;
    } catch (err) {
      if (!(err instanceof TypeError && err.cause)) throw err;
      console.warn('Network interrupted while publishing or checking downloads.');
    }
  }
  throw new Error('CMS publication failed. Re-run failed jobs for this tag.');
}

async function main() {
  const tag = process.env.GITHUB_REF_NAME;
  assert.equal(process.env.GITHUB_REPOSITORY, repo);
  assert.equal(process.env.GITHUB_REF_TYPE, 'tag');
  names(tag);
  const input = await publish(tag);
  checkRef(tag);
  await sync(input);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
