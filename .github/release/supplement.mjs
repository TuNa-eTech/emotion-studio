// One-time compatibility path for the tag created before Intel was supported.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { hash, names, sync } from './publish.mjs';

const repo = 'TuNa-eTech/emotion-studio';
const tag = 'v0.1.0';
const commit = '79c2f4f8f5111b2f930f8c38ebd05eddfd989bff';
const intel = names(tag).find(a => a.platform === 'macos-x64');
const checksum = intel.filename + '.sha256';
const gh = (...args) => execFileSync('gh', args, { encoding: 'utf8' }).trim();

export function inspect(release) {
  assert.equal(release.tag_name, tag);
  assert.equal(release.draft, false);
  assert.equal(release.prerelease, false);
  const find = name => release.assets.find(a => a.name === name);
  const original = names(tag).filter(a => a.platform !== intel.platform).map(({ filename }) => {
    const file = find(filename);
    assert.equal(file?.state, 'uploaded');
    assert.match(file.digest, /^sha256:[a-f0-9]{64}$/);
    return file.digest.slice(7) + '  ' + filename + '\n';
  }).join('');
  const digest = data => 'sha256:' + createHash('sha256').update(data).digest('hex');
  assert.equal(digest(original), find('SHA256SUMS')?.digest);
  const file = find(intel.filename);
  if (!file) return {};
  assert.equal(file.state, 'uploaded');
  assert.match(file.digest, /^sha256:[a-f0-9]{64}$/);
  const sha256 = file.digest.slice(7);
  const line = sha256 + '  ' + intel.filename + '\n';
  const sidecar = find(checksum);
  if (sidecar) assert.equal(sidecar.digest, digest(line));
  return { asset: { ...intel, sha256, size: file.size }, line, complete: !!sidecar };
}

async function main() {
  assert.equal(process.env.GITHUB_EVENT_NAME, 'workflow_dispatch');
  assert.equal(process.env.GITHUB_REF, 'refs/heads/main');
  assert.equal(process.env.GITHUB_REPOSITORY, repo);
  assert.equal(gh('api', 'repos/' + repo + '/commits/' + tag, '--jq', '.sha'), commit);
  const metadata = () => inspect(JSON.parse(gh('api', 'repos/' + repo + '/releases/tags/' + tag)));
  const upload = filename => gh('release', 'upload', tag, 'packages/' + filename, '--repo', repo);
  let state = metadata();
  if (!state.asset) {
    const expected = await hash(createReadStream('packages/' + intel.filename));
    upload(intel.filename);
    state = metadata();
    assert.deepEqual(state.asset, { ...intel, ...expected });
  }
  if (!state.complete) {
    writeFileSync('packages/' + checksum, state.line);
    upload(checksum);
    state = metadata();
    assert(state.complete);
  }
  await sync({ tag, changelog: '', assets: [state.asset] });
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();
