import assert from 'node:assert/strict';
import { generateKeyPairSync, sign } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { manifest, mirrorPlan, targetInfo, verifySignature } from '../tools/release/updates.ts';

test('三端及两种桌面架构使用同一目标协议', () => {
  for (const [platform, system, format] of [['darwin', 'macos', 'app'], ['win32', 'windows', 'nsis'], ['linux', 'linux', 'appimage']]) {
    for (const [arch, targetArch] of [['arm64', 'aarch64'], ['x64', 'x86_64']]) {
      assert.deepEqual(targetInfo(platform, arch), { target: `${system}-${targetArch}`, format });
    }
  }
});

test('更新元数据将版本、目标、格式和资产限制到本项目', () => {
  const release = manifest({ version: '1.2.3', target: 'linux-x86_64', format: 'appimage', filename: 'zhiji.AppImage', signature: 'test', size: 10 });
  assert.equal(release.url, 'https://github.com/matharts/zhiji/releases/download/v1.2.3/zhiji.AppImage');
  assert.equal(release.size, 10);
  for (const patch of [{ version: '1.2.3-beta.1' }, { filename: '../app' }, { format: 'nsis' }, { size: 0 }, { size: 512 * 1024 * 1024 }, { target: 'other' }, { signature: '' }]) {
    assert.throws(() => manifest({ version: '1.2.3', target: 'linux-x86_64', format: 'appimage', filename: 'zhiji.AppImage', signature: 'test', size: 10, ...patch }));
  }
});

test('签名校验拒绝缺失、损坏及非 Minisign 输入', () => {
  assert.equal(verifySignature(Buffer.from('update'), '', ''), false);
  assert.equal(verifySignature(Buffer.from('update'), 'not-a-signature', 'not-a-key'), false);
});

test('更新清单保留多行更新说明，并兼容没有说明的发布', () => {
  const input = { version: '1.2.3', target: 'linux-x86_64', format: 'appimage', filename: 'zhiji.AppImage', signature: 'test', size: 10 };
  const notes = '修复缩放后保存草稿的问题。\n可调整向心标记的位置。';
  assert.equal(manifest({ ...input, notes: `\n${notes}\n` }).notes, notes);
  assert.equal('notes' in manifest({ ...input, notes: ' \n' }), false);
  assert.equal('notes' in manifest(input), false);
  assert.throws(() => manifest({ ...input, notes: '新'.repeat(1366) }), /更新说明超过 4 KiB/);
});

test('国内镜像先完整验签，拒绝混入损坏或其他版本的发布资产', t => {
  const directory = mkdtempSync(join(tmpdir(), 'zhiji-mirror-test-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const header = Buffer.concat([Buffer.from('Ed'), Buffer.alloc(8, 1)]);
  const rawPublicKey = publicKey.export({ type: 'spki', format: 'der' }).subarray(-32);
  const key = Buffer.from(`untrusted comment: fixture\n${Buffer.concat([header, rawPublicKey]).toString('base64')}\n`).toString('base64');
  /** 使用测试密钥生成 cargo-packager 可读取的 Minisign 信封。 */
  function signed(bytes: Buffer): string {
    const signature = sign(null, bytes, privateKey);
    const trusted = sign(null, Buffer.concat([signature, Buffer.from('fixture')]), privateKey).toString('base64');
    return Buffer.from(`untrusted comment: fixture\n${Buffer.concat([header, signature]).toString('base64')}\ntrusted comment: fixture\n${trusted}\n`).toString('base64');
  }
  const targets = [
    targetInfo('darwin', 'arm64'), targetInfo('darwin', 'x64'),
    targetInfo('win32', 'x64'), targetInfo('linux', 'x64'),
  ];
  const assets = targets.map(({ target, format }) => {
    const filename = `zhiji-${target}.bin`;
    const manifestName = `latest-${target}.json`;
    const bytes = Buffer.from(filename);
    const payload = JSON.stringify(manifest({ version: '1.2.3', target, format, filename, signature: signed(bytes), size: bytes.length }));
    writeFileSync(join(directory, filename), bytes);
    writeFileSync(join(directory, manifestName), JSON.stringify({ payload, signature: signed(Buffer.from(payload)) }));
    return { filename, size: bytes.length, manifestName };
  });
  assert.deepEqual(mirrorPlan('v1.2.3', directory, key), { tag: 'v1.2.3', assets });
  assert.throws(() => mirrorPlan('v1.2.4', directory, key), /版本或目标不匹配/);
  writeFileSync(join(directory, assets[0].filename), Buffer.alloc(assets[0].size));
  assert.throws(() => mirrorPlan('v1.2.3', directory, key), /验签失败/);
});
